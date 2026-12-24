# subway-cli

NYC Subway arrivals and service alerts in your terminal. It works out of the box, with
no API keys or accounts required: `subway` reads the MTA's public realtime feeds. Name
a station and it shows the next trains in each direction, under the station's own
platform signs, followed by the service alerts that affect them. It runs on macOS,
Linux and Windows.

<p align="center">
  <img src="demo/demo.gif" width="800" alt="subway showing the next trains at 14 St-Union Sq, the six stations called 86 St and the 6 picking one, subway follow tracking a 6 train toward 14 St-Union Sq with the next one after it, a favorite of two stations with a walking time, and the service alerts for the F">
</p>

```
$ subway union sq
14 St-Union Sq                                                  updated 11:23:55
↑ Uptown & Queens · 8 Av · Uptown & The Bronx
   4   Woodlawn                 now   7  15  25
   6   Pelham Bay Park          now   9  17  25
   N   Astoria-Ditmars Blvd     now  11  19
   L   8 Av                       2   6  10  18  23
   Q   96 St                      3   6  15  23  29
   R   Forest Hills-71 Av         4  10  29
   5   Eastchester-Dyre Av       18

↓ Downtown & Brooklyn · Brooklyn
   L   Canarsie-Rockaway Pkwy   now   4   9  13  18  22  27
   4   Crown Hts-Utica Av       now  18  28
   6   Brooklyn Bridge-City Ha…   1  10  18  24
   Q   Coney Island-Stillwell …   3  11  21  29
   N   Coney Island-Stillwell …   6  15  28
   R   Bay Ridge-95 St            7  20
   5   Bowling Green             12

⚠ Delays    Downtown  E   F   R  trains are running with delays while we conduct
            track maintenance in Queens.
• Reduced    5  runs every 20 minutes · Nov 14 - 15, Sat and Sun, days and
            evenings
• Reduced    6  runs every 8 minutes · Nov 14 - 15, Nov 21 - 22, Nov 28 - 29,
            Dec 5 - 6, and Dec 12 - 13, Sat and Sun, days and evenings
  + 6 more alerts on these lines · subway alerts union sq
```

In a terminal, each line's badge is in its official color.

## Install

| Channel | Command |
|---|---|
| Homebrew (macOS, Linux) | `brew install ghaliomar/tap/subway-cli` |
| Shell installer (macOS, Linux) | `curl --proto '=https' --tlsv1.2 -LsSf https://github.com/ghaliomar/subway-cli/releases/latest/download/subway-cli-installer.sh \| sh` |
| PowerShell installer (Windows) | `irm https://github.com/ghaliomar/subway-cli/releases/latest/download/subway-cli-installer.ps1 \| iex` |
| Prebuilt binary with cargo-binstall | `cargo binstall subway-cli` |
| crates.io, built from source | `cargo install --locked subway-cli` |
| Direct download | archives for macOS, Linux and Windows on the [releases page](https://github.com/ghaliomar/subway-cli/releases) |

Homebrew installs the man page and the bash, zsh and fish completions too; update with
`brew upgrade subway-cli`. The shell and PowerShell installers put `subway` in
`~/.local/bin` (`%USERPROFILE%\.local\bin` on Windows) and add it to your `PATH` if
needed; run the installer again to update. Every release archive includes the man page
and the completion scripts.

### From source

You need [Rust](https://rustup.rs) 1.100 or newer, and a C compiler for
[aws-lc-rs](https://aws.github.io/aws-lc-rs/requirements/index.html), the
cryptography library behind the secure connection to the MTA (on macOS, the Xcode
Command Line Tools: `xcode-select --install`). Then `cargo install --locked subway-cli`,
or, for the latest unreleased code:

```sh
cargo install --locked --git https://github.com/ghaliomar/subway-cli subway-cli
```

Either puts `subway` in `~/.cargo/bin`. Run the same command with `--force` to update
it, and `cargo uninstall subway-cli` to remove it.

## Usage

```sh
subway union sq                  # the next trains at a station; no quotes needed
subway union sq -l L             # only some lines (-l 4,5,6 or -l 4 -l 5)
subway jay st -l FX              # only the F express (6X and 7X work the same way)
subway bergen st -l F            # the F's Bergen St, not the 2 and 3's
subway union sq -d up            # one direction: N/up or S/down (also uptown/downtown)
subway bedford av --watch        # refresh every 30 seconds until Ctrl-C
subway bedford av -d up -w --bell 5  # ...and ring the bell when a train is 5 minutes away
subway bedford av --json         # the board as JSON for scripts (with --watch, one line per refresh)
subway times sq --window 15      # look 15 minutes ahead instead of 30
subway bedford av --walk 6       # dim the trains you can't walk to in 6 minutes
subway union sq --trips          # each train's trip ID
subway follow union sq -l L -d down  # where the next downtown L is, and its stops
subway search bedford            # find stations, their stop IDs and accessibility
subway search bedford --json     # the same, as JSON for scripts
subway search 86 st --accessible # only the stations with step-free access
subway 626                       # a stop ID works anywhere a name does
subway                           # your default favorite, once you've set one
subway -w                        # ...options work without a station then
subway alerts                    # disruptions across the system right now
subway alerts --upcoming         # alerts starting in the next 7 days, to plan ahead
subway alerts -l L --json        # alerts for the L, as JSON for scripts
```

`subway <station>` is short for `subway show <station>`. Without a station, it shows
your [default favorite](#the-default-favorite); with no default, `subway` alone
prints the help, and options alone, as in `subway -w`, are a usage error that says
how to set one. `subway --help` lists the commands, and `subway help <command>`
explains each one.

The commands `subway` suggests, in its errors and notes and under the board, quote
names and words as POSIX shells such as bash and zsh, and fish, read them, so they
can be pasted as they are; in PowerShell, a quoted name may need its quotes adjusted.

Lines are routes as riders name them, plus `6X`, `7X` and `FX` for an express alone.
A line that doesn't exist, such as `-l AX`, is an error that lists the lines there
are. Alerts don't tell a route's express from its local, so `subway alerts -l FX` is
the F's alerts.

Station names are matched loosely: `14th street`, `union square` and `unoin sq` all
find 14 St-Union Sq. A [favorite](#favorites)'s name comes before a station's, so a
favorite called `work` is shown rather than York St. A stop ID comes before both: it
always means its station, in any case, even if a favorite has that name. If a name
matches several stations (there are six called 86 St), you get a list. Add a line,
route or borough to narrow it down (`86 st lex`, `86 st 6`, `86 st brooklyn`), or use
the stop ID from the list:

```
$ subway 86 st
86 st matches several stations:
   R44  86 St [R] — 4th Av, Brooklyn
   N10  86 St [N] — Sea Beach, Brooklyn
   A20  86 St [B C] — 8th Av - Fulton St, Manhattan
   121  86 St [1] — Broadway - 7Av, Manhattan
   626  86 St [4 5 6] — Lexington Av, Manhattan
   Q04  86 St [Q] — Second Av, Manhattan
Add a line, route or borough to narrow it down (e.g. 86 st lex), or use the stop
ID on the left.
```

`-l` helps to tell which station you mean, on the board, in `subway alerts` and in
`subway follow`: `subway bergen st -l F` is the F's Bergen St, not the 2 and 3's, and
`subway atlantic av -l Q` is Atlantic Av-Barclays Ctr, not the L's Atlantic Av. A
station that the name alone doesn't find has to have a name, or a part of one, that
begins with it, as Lexington Av/53 St does for `53 st`: `116 st -l A` isn't Rockaway
Park-Beach 116 St. With several lines, a station that any of them stops at counts. If
they stop at several stations the name could mean, only those are listed. If they stop
at none, it's as without `-l`, since a train can be rerouted there, or stop there only
at night; if that lists several, it also names a station where they do stop whose name
has the same words. A stop ID still means its own station, whatever `-l` says, and so
does a [favorite](#favorites). `subway fav add` goes by `-l` the same way, so a
favorite shows what `subway` shows for the same words.

### Reading the board

**Arrows:** ↑ is the "northbound" platform and ↓ the "southbound" one, in the MTA's
railroad sense, which isn't always compass north. ↑ on the L goes west to 8 Av, ↑ on
the 7 goes east to Flushing, and at most Brooklyn stations ↑ means towards Manhattan.
That's why each arrow is followed by what the station's own platform signs say, such
as `↑ Uptown & The Bronx`. `-d up` and `-d down` follow the arrows.

Each row is one line and destination, soonest first, with the minutes until each train
running across; `now` means it's due within the minute. `…` at the end of a row means
more trains didn't fit the terminal's width. The destination is the last stop the MTA's
data lists for the train now, even if its trip normally goes elsewhere. Trains that end
their trip at the station aren't shown. A terminal 120 or more columns wide shows the
two directions side by side.

**Walking time:** `--walk 6` says it takes you 6 minutes to reach the platform. The
trains due sooner, which you can't walk to in time, stay on the board, in case you run
for it, but their times are dimmed, as times of a minute or less always are. A time is
dimmed when the minutes it shows are below your walking time: `5` with `--walk 6`,
but not `6`. The window still counts from now, so `--window 30 --walk 6` shows the
same trains as `--window 30`. It takes 0 to 60 minutes. A [favorite](#favorites) can
save a walking time, which `--walk` overrides; `--walk 0` turns it off for one run.
Whichever it comes from, the board's header says it, dim, before the time, so you
know why some times are dimmed:

```
Bedford Av                                         6 min walk · updated 11:23:55
```

A favorite of several stations shows each station's own on its board, and nothing
on the board of a station without one. Where the station's name doesn't fit beside
both, as on a narrow terminal, the name keeps its line and the walking time moves
to the line below, under the time. Dimming needs colors: without them (`NO_COLOR`,
or output to a file or a pipe), the dimmed times look like the others, though the
header still says the walking time, so scripts should read `catchable` in the
[JSON](#json-output) instead.

A ◆ after a line, as in `6◆`, marks an express: the 6 and 7 expresses, and the F
express in Brooklyn. `-l 6` shows every 6, express or not; `-l 6X` only the express.

When no train is due in the window, the board says when the next one is, if the MTA's
data has one in the next three hours: `No trains in the next 30 min · next in 52 min`,
or past an hour, `· next at 5:22 PM`. It's the next train `-l` and `-d` let through, so
with `-l FX`, the next F express.

**Trains that may not come:** a time followed by `?`, as in `9?` or `now?`, is a train
that hasn't left its first stop on time, so it may not come. The MTA's data has
scheduled trips that no train runs: they sit at their first stop while trains run past,
count down to `now` on the boards down the line, and disappear. `subway` marks a trip
that's still at its first stop 5 minutes after it was due to leave, if no train has been
assigned to it yet, and any trip still there 10 minutes after; its time is dimmed, and
the `?` takes the space after it, so the times stay lined up. Lateness counts by the
time the MTA's data is from, not the clock, so data that has stopped updating doesn't
mark more trains as it ages. A board that marks a train says what `?` means, once,
under the trains (under the last board, for a favorite of several stations):

```
14 St-Union Sq                                                  updated 21:47:32
↑ Uptown & Queens · 8 Av · Uptown & The Bronx
   6   Parkchester              now?  5
   4   Woodlawn                 now  21
   L   8 Av                       3   8  12  16  23  27
   5   Eastchester-Dyre Av        5  15  25
   6   Pelham Bay Park            5  12  18  24

↓ Downtown & Brooklyn · Brooklyn
   L   Canarsie-Rockaway Pkwy   now   5   9  14  19  24  29
   5   Bowling Green              7
   6   Brooklyn Bridge-City Ha…   8  13  21  27?
   4   New Lots Av                9  18
? train hasn't left its first stop on time, so it may not come
```

**Trip IDs:** `--trips` gives each train's trip ID, the MTA's name for its trip, such
as `063100_6..S01R`. Each train then has a row of its own, soonest first, with its ID
after its time, dim:

```
$ subway bedford av -d down --window 10 --trips
Bedford Av                                                      updated 11:23:55
↓ Canarsie - Rockaway Parkway
   L   Canarsie-Rockaway Pkwy   1  067700_L..S
   L   Canarsie-Rockaway Pkwy   6  068150_L..S
```

IDs are always shown whole: where they don't fit beside the times with the
destinations uncut, as on a narrow terminal, each goes on the line below its row,
under the destination. When no train is due in the window, `next in 52 min` is
followed by the next train's ID. The [JSON](#json-output) always has them, as
`trip_id`.

The next train after the window can be marked too: `next in 52 min?`. Marked trains
aren't hidden, since a few real trains a day leave that late and still come. Nor are all
such trips marked: one can't be told from a real train until it's late, so near its first
stop it may be marked only in its last minutes, or not at all. It's mostly the 1 2 3 4 5
6 7 trains: the L and A C E drop the trips they won't run. The `?` shows without colors
too; in the [JSON](#json-output), it's `likely_ghost`.

The `updated` clock, like every time `subway` shows, is New York time, whatever your
computer's time zone. If the MTA's data is more than two minutes old, or some of its
feeds couldn't be loaded, the board says so in yellow under the trains, and shows
what did load.

### Accessibility

`subway search` says which stations riders who need step-free access can use, from
the MTA's station data, in its Access column:

```
$ subway search union sq
Note: accessibility shows how each station was built. subway can't see elevator
or escalator outages yet, so an elevator may be out of service. Check
https://www.mta.info/elevator-escalator-status before you travel.
Stop ID  Station         Lines                        Borough    Access
R20      14 St-Union Sq   N   Q   R   W   L   4   5   Manhattan  accessible
                          6                                      (N Q R W L),
                                                                 no
                                                                 (4 5 6)
R32      Union St         R                           Brooklyn   no
R16      Times Sq-42 St   N   Q   R   W   A   C   E   Manhattan  accessible
                          1   2   3   7   S
```

The MTA's data says it platform by platform, and direction by direction:

- `accessible`: accessible in both directions.
- `↑ only` or `↓ only`: accessible for trains going one way only, the board's ↑ or ↓
  (see [arrows](#reading-the-board)). At 50 St on the C and E, `↓ only` means the
  downtown platform.
- `partial`: partly accessible, in a way the MTA's data doesn't spell out.
- `no`: not accessible.
- `unknown`: the MTA's data has a value its documentation doesn't list (`null` in
  the [JSON](#subway-search---json)).

The MTA's notes follow in parentheses when it has any. They say which trains a
platform accessible one way only is for, which can be narrower than the arrow:
`↑ only (Uptown local only)` at 86 St on the Lexington Av line means the uptown
local platform, not the express one.

When a station's platforms differ, it gives each word with the lines it's for, and
any notes after a colon, as at 14 St-Union Sq above, or `↓ only (E F:
Manhattan-bound only), accessible (G 7)` at Court Sq. When that's too wide for the
terminal, it breaks between them and before each parenthesis first, so each line
reads on its own.

On a terminal too narrow for the table with every header and word whole, such as
with a large font, the Borough column is left out first, so words like `accessible`
stay whole and a screen reader reads them as words. Only a word too long even
then, such as `Clinton-Washington` at 40 columns, is split. The lines and names, or
else the stop IDs, still tell stations of the same name apart, and the
[JSON](#subway-search---json) always has the borough.

`--accessible` lists only the stations accessible on at least one line, even if only
one way or partly, so `subway search 86 st --accessible` leaves out the 86 Sts with
no step-free access.

This is how each station was built. Whether an elevator is working today is another
matter: `subway` can't see the MTA's elevator and escalator outages yet, since the
MTA's feed of them needs an API key, which `subway` does without. So every search
says so on stderr, in yellow, and in its [JSON](#subway-search---json), and nothing
turns the note off. Check the MTA's
[elevator and escalator status](https://www.mta.info/elevator-escalator-status)
before you travel.

## Following a train

`subway follow` shows one train on its way: how long until it's at your station, where
it is now, and the stops around it, drawn along its line:

```
$ subway follow 1 av -l L -d down
 L   Canarsie-Rockaway Pkwy                                     updated 11:23:55
2 min to 1 Av · left 6 Av, next 14 St-Union Sq

  ○   8 Av
  │
  ○   6 Av
  L   on its way
  ●   14 St-Union Sq            <1
  │
  ●   3 Av                       1
  │
  ◉   1 Av                       2 min   your stop
  ●   Bedford Av                 6
  ●   Lorimer St                 7
  ●   Graham Av                  8
  ┊   15 stops not shown
  ●   Canarsie-Rockaway Pkwy    35       last stop
```

- **The line's badge is the train.** Between two stops, its row says `on its way`; at a
  stop, `train is here`, or `waiting to leave` if it has yet to leave its first. That's
  where the MTA reports the train, not a guess from its times: when the MTA doesn't say,
  the row says `position unknown`. If the MTA has no train for the trip yet, only its
  schedule, the badge is dim and the row says `no train yet`: it stays at its first
  stop, or where its schedule was when `subway` found it, since no train moves it.
- **`◉` is your stop**, the station you picked the train at. `●` is a stop ahead, with
  the minutes until the train is due there, rounded down: `<1` under a minute, and
  `due` at the train's next stop when its time has passed but the train isn't reported
  there. A stop has no minutes where the MTA's times can't be right, as when they'd put
  the train there sooner than at a stop before it, but yours always has a time.
- **`3+` is at least 3 minutes, for a train that's late.** When a train should have left
  its first stop by now, or reached its next one, but hasn't, the MTA's times for the
  stops after that often stay as they were, and would run down while the train stands
  still. So `subway` counts those stops from now, with the time between them that the MTA
  gives. Once the train is a minute late, their minutes have a `+`, and the summary says
  what it's late for. So it is for a trip without a train that should have left its
  first stop, though it may never leave. One that's further on by its schedule isn't
  counted that way, as there's no telling where a train for it would be: once its time
  at your stop has passed, that says `was due 2:10 AM`.

  The MTA's data often puts a Staten Island Railway train a whole run from its last stop,
  such as 42 minutes, however close it is. Its time there is then worked out from the
  stop before and what other trips take from there.
- **`○` is a stop the train has left.** The MTA's data lists only the stops ahead, so
  `subway` sees them go from one refresh to the next. When it first finds a train, it
  works them out from the trains behind it on the same line, and leaves out any they
  don't confirm. So there may be few of them, or none, at first. Your stop stays after
  the train has left it, with the time it did: `your stop · left 8:29 PM`, or just `left`
  if `subway` wasn't watching at the time, as while a laptop sleeps.
- **`┊` stands for stops not shown**, far from both the train and your stop, so a long
  trip fits the terminal, and says how many they are. Above the first stop shown, it
  counts those the train has left, as far as they're known; a `│` there says only that
  the trip didn't start at that stop. `--all-stops` shows them all, ahead of the train and
  behind it, with the track drawn between all of them.

The line under the header sums it up: how long until the train is at your stop, then
where it is now.

| It says | When |
|---|---|
| `8 min to 14 St-Union Sq · leaves 8 Av in 2 min` | The train is waiting at its first stop; `waiting to leave 8 Av` once it should have left |
| `3+ min to 14 St-Union Sq · late leaving 8 Av` | It should have left its first stop, or the one it's at, over a minute ago; `Was due to leave at 5:05 AM` if that's your stop |
| `Maybe 8 min to 14 St-Union Sq · scheduled to leave 8 Av in 2 min` | No train is assigned to the trip yet, so it may not come (see below); `Maybe 6+ min` and `was due to leave 8 Av` once it should have left |
| `6 min to Jay St-MetroTech · at Delancey St-Essex St` | It's at a stop before yours |
| `3+ min to 14 St-Union Sq · late reaching Astor Pl` | It should have been at its next stop, before yours, over a minute ago |
| `3 min to Bedford Av · left 1 Av` | Yours is its next stop |
| `Due now at Bedford Av` | Yours is its next stop and its time has passed, but the MTA doesn't report it there yet |
| `Was due at Bedford Av at 2:10 AM · left 1 Av` | The same, over a minute after that time |
| `Was due at Bedford Av at 2:10 AM · no train yet` | The trip's time at your stop has passed by its schedule, and no train is assigned to it |
| `At Jay St-MetroTech now` | The MTA reports it at your stop |
| `Left Jay St-MetroTech 3 min ago, at 8:29 PM · next Bergen St` | It has left your stop |
| `No longer due at Jay St-MetroTech · at 42 St-Bryant Pk` | The MTA's data no longer has it stop at yours: it was sent another way, or the data is wrong for a moment |
| `No time yet for Jay St-MetroTech · at 42 St-Bryant Pk` | The MTA's data still has it stop at yours, but doesn't say when |
| `Rerouted · this train won't stop at Jay St-MetroTech` | That has lasted 2 minutes, and the train can't have made your stop before it went |

On a terminal too narrow for some of these, it always takes two lines, the second for
where the train is, so that the track under it stays in place.

**The next train:** picked at a station, `subway follow` also says when the next train on
the same line, going the same way, is due there. While yours is coming, that's in a dim
line under the track, `Next 6 at your stop in 7 min`, as yours is still the answer. Once it
has left your stop, may not come, isn't in the MTA's data or won't stop there, the next one
is the answer, so the summary says when it's due instead of where yours is: `Left 14
St-Union Sq 2 min ago · next 6 there in 5 min`, or `next 6 at your stop` where the summary
doesn't name the station, as `Lost track of this train 1 min ago`. It's the first due after
yours, or once yours is no longer the answer, the first due from now, as `--next` counts
them, and never yours under another ID: the bare base of its trip ID, such as `105400_2..N`
for `105400_2..N14R`, is the same trip renamed, or its schedule's copy, but another trip on
the same base, such as `038250_F..N54R` beside `038250_F..N21R`, is another train. One that
may not come is `maybe` so, as in `next 6 there, maybe in 5 min`, as yours would be if you
followed it, and one that's late has a `+`: at least that many. Its minutes are as `subway
follow` shows them once you follow it. With a favorite's walking time, it's the next one you
can walk to in time, due in that many minutes or more as `subway follow` shows it: a late
train counts from now, so it can be one that its board dims, by the MTA's time, though it
can't be there that soon. The train followed is still the next due.

Whenever the next train is in the summary, the command that follows it, with your station
marked, is under the track, dim: `To follow the next one: subway follow 128 --trip
027200_1..N03R`, by the stop ID of the platform it's due at, which always means its station.
What it's for goes on the line above where both don't fit on one, and on a narrow terminal,
only what comes after `subway follow`: `128 --trip 027200_1..N03R`. It's there only for a
trip ID of letters, digits, `_` and `.`, as all of the MTA's are, which every shell takes as
it is, as it does stop IDs; the JSON has any other. `subway follow` never
switches to another train by itself, not even with `--watch`. The next train is worked out
again at each refresh, and when the MTA's data for the line can't be loaded, nothing is said
rather than something old. Without a station, as with `--trip` alone, there's no next
train to say.

There are two ways to pick the train:

- **At a station**, a name, a stop ID or a [favorite](#favorites) of one station, with
  its line (`-l`) and direction (`-d`): the next train due there on that line going that
  way, or with `--next 2` the one after it, up to `--next 10`, among those due in the
  next three hours. A train that has already left the station isn't the next one, though
  a board can still list it for a few seconds. They're in the order of the times `subway
  follow` shows, so a train that's late, or a trip without a train that should have left
  its first stop, can come after one that a board lists under it. `-l` and `-d` can be
  left out where the station settles them: `subway follow bedford av -d up` needs no
  `-l`, since only the L stops there, and at a terminal, where trains leave one way, no
  `-d`. Otherwise, leaving them out is an error (exit 2) that lists the station's lines
  and directions, with a command that would pick a train there. `-d both` doesn't pick a
  direction.

  If there's no such train, the error (exit 1) says that the MTA's data lists none, not
  that none is due: the data can list a trip later that's due in the same three hours.
  It also names any feed that couldn't be loaded, as the train may be in it. Where the
  line's trains end, going that way, there's none to catch, and the error says so, with a
  command that follows one on its way there from an earlier stop, if the data has one:
  `subway follow 8 av -l L -d up` suggests `subway follow L02 -l L -d up`, for 6 Av.

  The line also helps to tell which station you mean, [as on a board](#usage): `subway
  follow bergen st -l F` is the F's Bergen St, not the 2 and 3's. If the line stops at
  none of the stations the name could mean, the error says that it doesn't normally
  stop there, and which lines do; its train can still be followed, with a direction,
  when it stops there after all, at night or rerouted.

  `subway follow home` follows the next train on the line and in the direction the
  favorite `home` saves, as its board shows them; `-l` and `-d` give others, at the
  same station. Its walking time counts only for the [next train](#following-a-train),
  not for the one followed. A favorite's name wins over a station's, as for a board, and a
  stop ID over both. A favorite of several stations is an error (exit 2) that lists them,
  with a command that follows a train at the first. `subway follow` alone doesn't follow
  the default favorite: it prints its help.
- **By its trip ID**, with `--trip`, exactly as [`--trips`](#reading-the-board) shows
  it on a board, or as the board's [JSON](#json-output) gives it in `trip_id`:
  `subway follow --trip 068150_L..S`. No stop is marked as yours, as no station is
  named, and the summary is about the next stop and the last: `Next stop 68 St-Hunter
  College in 1 min · last stop Parkchester in 29 min`. With a station before it, as in
  `subway follow 1 av --trip 068150_L..S`, that station is your stop, as if the train
  were picked there: the summary counts to it, it's always on the track, the next train
  there is said, and watching ends if the train won't stop there. The station is named as
  when the train is picked there, a favorite's walking time counts for the next train, and a
  favorite of several stations is a usage error (exit 2); `-l`, `-d` and `--next` don't go
  with `--trip` (exit 2), as the trip says which train it is. A trip that doesn't stop
  there, as far as the MTA's data has it when it's found, is an error (exit 1), as a trip
  that isn't in the data is. A trip ID that isn't 1
  to 64 printable ASCII characters is a usage error (exit 2); one that isn't in the
  MTA's feeds is an error (exit 1) that says so, as when the trip has ended or hasn't
  started yet. Every feed is searched, so any train on any board can be followed.

**A train that may not come** gets a warning in yellow above its stops: `It should have
left by now, so it may not come`, for one still at its first stop that the board would
mark with [`?`](#reading-the-board), or else `No train is assigned to this trip yet, so
it may not come`, when the MTA's data says no train has been given the trip yet, as for
a trip that hasn't started. Either can still come, so the summary says `Maybe 8 min to
14 St-Union Sq`: it's a warning, not a verdict. The minutes are then dim, with a `?`, as
on the board (`8?`). A trip without a train is only a schedule, so nothing says that a
train is at a stop or has left one, even though the MTA's data for the lettered lines
moves some such trips from stop to stop as scheduled, and if the trip is over without a
train ever assigned, the view says so and shows no stop as left. The stops that the data
drops on the way stay on the track, yours too, as a train often comes late and makes
them. Once a train is assigned, the view shows where that train is, which can be back at
the first stop.

**A train that ends elsewhere** than its trip normally does gets a warning too, in the same
place: `Goes to Ozone Park-Lefferts Blvd this time, not Far Rockaway-Mott Av`. It can have
been rerouted, or just end sooner. The first is the last stop the MTA's data lists for it, as
on the top line, and the second is where trains with its trip ID go, or if the ID doesn't tell,
as on the 7, where it was going when `subway follow` found it. The warning goes away if the
train gets its old last stop back.

At night, the MTA's data has no time for the L's last stop in Manhattan, 8 Av. It's on the
track all the same, `last stop`, without minutes.

The MTA's data sometimes lists a trip twice: the train running it, and a copy of its
schedule that no train runs, still at its first stop. `subway follow` follows the
train: the copy that has left its first stop, or else the one predicted later. A trip
listed twice counts once for `--next`.

**Watching it:** with `--watch` (or `-w`), `subway follow` keeps following the train
past your stop, refreshing every 30 seconds, or every `--interval` seconds, or as often
as the `interval` [setting](#settings) says, until its trip ends; then it leaves the
last view on the screen, `This train's trip is over`, with when it was due at its last
stop, and exits 0. Ctrl-C stops it sooner, as for a [board](#watch-mode). Once the
train is close to your stop, the stops keep their places on the screen and the train
moves along them, until it's past the third stop after yours; then your stop moves to
the top.

It also ends, and exits 0, when the MTA sends the train where it won't stop at your
station: `Rerouted · this train won't stop at Jay St-MetroTech`. That's said once your
stop has been gone from the train's list for 2 minutes, by the MTA's data, as a stop can
go by mistake and come back. If the train still stops at your station, but on other
tracks, it's followed as before, with a warning if that's another platform than its
line's: `At W 4 St-Wash Sq it stops on the B D F M platform, not the A C E one`. That's
by the lines that stop there in the daytime, so it's also said of a train that uses
another platform at night, as the N and the Q have at Canal St.

A train keeps its trip ID nearly all the way, but now and then the MTA's data drops it
for a moment, or renames it:

- If the trip is renamed in the usual way, keeping its start time, line and
  direction, as `105400_2..N14R` becoming `105400_2..N`, it's followed under its new
  ID at once, even if the schedule's copy of it stays under the old one. The view says
  nothing of it, as nothing changes for you; the [JSON](#subway-follow---json) has both
  IDs.
- If it leaves the data with only one or two stops to go, it has ended once its last
  stop is due, or up to 2 minutes before. One lost earlier hasn't, even if all its times
  have passed, as those of a train that's stuck: nothing says that the train got there.
- If a new train on the same line, express or not alike, going the same way, is due
  at one of its stops within 2 minutes of when it was, that train is taken to
  continue it, as when the MTA gives a train a new trip mid-line.
- Otherwise it's missing: `Lost track of this train 1 min ago`, with when it was
  expected at your stop. For up to 5 minutes it stays where it was, marked `last seen
  here`, in case it comes back or a train takes over. After that, the view says `Don't
  count on this train`, and watching ends.

A train that was in the data at the same time as the one followed is another train,
so it doesn't take over: the schedule's copy of a trip, or an express just ahead of a
local. The one exception is the usual rename, which can overlap for a moment: a trip
whose ID is just the base, such as `124450_6..N`, takes over from `124450_6..N01R`. A
train that moves to another line's feed, as rerouted trains can, is followed there.
The 5 minutes count by the MTA's data, not the clock, so data that stops updating doesn't
end the watching sooner, though how long ago the train was lost does go by the clock. If
the feeds can't be reached for a while, the view keeps counting down from the last data
that loaded, and says so. With `--json`, it
prints a line of JSON for each refresh.

**Service alerts** for the train's line and direction come under it, as [under a
board](#service-alerts): up to four, then `+ N more`, with the command that lists them
all, such as `subway alerts -l F -d down`. They're those along the whole line, those at
the stops ahead of the train, and service changes under way at stops it passes by. The
MTA's realtime data leaves the stops a train skips out of its list without a word, so
when the F runs express, the alert is what says so: `Coney Island-bound F runs express
from Smith-9 Sts to Kings Hwy`. An alert that `subway` can tell is only about stops
behind the train is counted, not listed; where the stops it has left aren't known, one
can still be listed.
`--no-alerts`, or `alerts = false` in the [settings](#settings), leaves them out.

**Warnings about the data** are only about the feed the train is in: that it couldn't
be loaded, or is old. Every feed is fetched, to find the train, but one that carries
other lines says nothing about this one. The JSON names every feed that failed.

`follow` is a command, so a favorite called `follow` is hidden by it, and the
[note](#favorites) about such favorites names it.

## Service alerts

The board ends with the alerts that matter for what you're looking at, from the MTA's
alerts feed:

```
$ subway 86 st lex
86 St                                                           updated 11:23:55
↑ Uptown & The Bronx
   6   Pelham Bay Park            1   7  14  23
   5   Eastchester-Dyre Av        7  27
   4   Woodlawn                   9  16  24

↓ Downtown & Brooklyn ⚠
   6   Brooklyn Bridge-City Ha… now   7  16  22
   4   Crown Hts-Utica Av         3  13  18  26
   5   Bowling Green             18

• Planned   In Manhattan, downtown  4  local and  6  skip 116 St, 110 St, 103
            St, 96 St, 77 St, 68 St and 51 St · Nov 13 - 16, Nov 20 - 23, and…
• Planned   In Manhattan, downtown  4   5   6  skip 86 St · Nov 13 - 16, Nov 20
            - 23, and Nov 27 - 30, Fri 9:45 PM to Mon 5:00 AM
• Reduced    5  runs every 20 minutes · Nov 14 - 15, Sat and Sun, days and
            evenings
• Reduced    6  runs every 8 minutes · Nov 14 - 15, Nov 21 - 22, Nov 28 - 29,
            Dec 5 - 6, and Dec 12 - 13, Sat and Sun, days and evenings
  + 2 more alerts on these lines · subway alerts 86 st lex
```

- **Which alerts:** the ones that name this station, plus line-wide ones (delays,
  reduced service) for the lines you're looking at, including any train rerouted
  through the station. Alerts for one direction respect `-d`. Planned work elsewhere
  on your lines is only counted, in the last line.
- **Order:** delays and other disruptions (⚠, yellow) come before planned work and
  notices (•, dim). At most 4 are shown, each cut to 2 lines.
- **Coming up:** an alert that's about to start is dimmed and says when it starts,
  such as `from 9:45 PM`.
- **⚠ after a direction's heading:** a service change affects that platform right
  now, such as trains skipping the station. The realtime feed doesn't always reflect
  these, so trains may still be listed.
- **`+ N more`:** how many alerts weren't shown, and the command that shows them all.
- `--no-alerts` leaves the alerts out, as `alerts = false` in the config file's
  [settings](#settings) does every time.

`subway alerts` shows alerts in full, with when they apply and the MTA's description:

```sh
subway alerts 86 st lex          # for a station: at the station, line-wide, elsewhere on its lines
subway alerts bergen st -l F     # -l helps to tell which station, as on the board
subway alerts home               # favorites work too, with their saved lines and direction
subway alerts commute            # a favorite of several stations: the alerts for all of them
subway alerts -l 7               # for some lines
subway alerts                    # the delays and disruptions under way across the system
```

For a favorite of several stations, the alerts are those for all of them, each once:
the first group is then "At these stations", and the title names each station, with
its lines and direction. `-l` and `-d` apply to every station, as on the board.

The default favorite is only for the board: `subway alerts` without a station is
always the whole system.

`-d` narrows the alerts for a station, a favorite or lines to one direction, so it
needs one of them: `subway alerts -d up` alone is a usage error (exit 2), with
`--upcoming` too, rather than the whole system's list with `-d` ignored. `-d both`
narrows nothing, so it's accepted anywhere.

```
$ subway alerts
Current disruptions

⚠ Delays    Downtown  E   F   R  trains are running with delays while we conduct
            track maintenance in Queens.

⚠ Delays    Uptown  F  trains are running with delays while we conduct track
            maintenance in Brooklyn.

⚠ Delays     7  trains are running with delays in both directions after we moved
            a train that had its brakes activated at Court Sq.

⚠ No data   Downtown  1  trains are stopping at 116 St-Columbia University,
            Cathedral Pkwy-110 St, and 103 St, but real-time arrival information
            may be unavailable
            What's happening?
            Technical issue
```

### Alerts coming up

`subway alerts --upcoming` lists what's coming over the next days instead, such as
planned weekend work, for planning a trip ahead:

```sh
subway alerts --upcoming           # across the system, starting in the next 7 days
subway alerts home --upcoming      # for a station or favorite
subway alerts -l 2 --upcoming      # for some lines (-d narrows to one direction)
subway alerts --upcoming --days 3  # 3 days ahead instead of 7 (1 to 30)
```

```
$ subway alerts -l 2 --upcoming
Alerts starting in the next 7 days · 2

Sun Nov 15
• Planned   In the Bronx, Manhattan-bound  2  skips Jackson Av All trains at 3
            Av/149 St board from the uptown platform
            from 4:45 AM · Nov 15, Sunday, 4:45 AM to 10:00 AM
            For service to this station, take the  2  to 3 Av/149 St and
            transfer to an uptown  2 .
            For service from this station, take the  2  to Intervale Av and
            transfer to a Manhattan-bound  2 .
            Travel tip:
            Bx4 bus service is available on Westchester Av at Jackson Av after
            5:50 AM; transfer to the  2  at 3 Av/149 St.
            What's happening?
            Track maintenance

• Reduced    2  runs approximately every 15 minutes
            from 7:45 AM · Nov 15, Sunday, 7:45 AM to 10:00 AM
             2  operates on a modified schedule because trains are running on a
            single track at 3 Av-149 St.
            What's happening?
            Track maintenance
```

- **Which alerts:** every alert with a period starting within the next 7 days that
  isn't under way already: an alert in effect now is in `subway alerts` instead, even
  if it happens again later. Without a station or `-l`, that's the whole system,
  which makes a long list; pipe it to `less`. A station or favorite, or `-l` (with
  `-d` for one direction), narrows it as it does for `subway alerts`, but a station's
  alerts aren't grouped.
- **Order:** by the day each alert next starts, in New York time, then by when it
  starts that day.
- **When:** each alert says when it next starts, followed by the MTA's own words for
  when it applies, which cover the rest of its periods. An alert that recurs, such as
  every weekend, is listed once, at its next start.
- **`--days N`** looks from 1 to 30 days ahead instead of 7, to the same time of day
  in New York. It only goes with `--upcoming`: on its own, it's a usage error.

## Favorites

```sh
subway fav add home bedford av             # save a station under a short name
subway fav add work union sq -l 4,5,6      # ...optionally with only some lines
subway fav add commute bedford av -d up    # ...and/or one direction
subway fav add home bedford av --walk 6    # ...and/or the minutes it takes you to walk there
subway fav add commute nassau av --append  # ...or add a station to one
subway home                                # -l, -d and --walk on the command line override what's saved
subway commute -d both                     # e.g. both directions just this once
subway fav default home                    # make home the default: `subway` alone shows it
subway fav list
subway fav list --json                     # the same, as JSON for scripts
subway fav rm work
subway fav rm commute --station nassau av  # remove one station from a favorite
```

A favorite's name can't be one of `subway`'s commands (`show`, `alerts`, `follow`,
`search`, `fav`, `completions`, `help`), since the command would run instead. A favorite with
such a name, written by hand or saved before a release added the command, is hidden
by it: showing a station's trains or alerts, and `subway fav list`, say so in a note
until it's renamed. Nor can a name be a stop ID, such as `L08` or `635`, in any case:
a stop ID always means its station, before any favorite, since it's the one way to
name a station that can't be mistaken for another, and the commands `subway` suggests
rely on it. `subway fav add l08 …` is a usage error (exit 2), and nothing is saved. A
favorite named like a stop ID, written by hand or saved by 0.2.0, is hidden by it, with
a note, as one named after a command is. Nor can a name start with `-`, as `subway -w`
reads it as an option; a favorite with such a name, written by hand, is used after `--`,
as in `subway -d up -- -w`.

A favorite's name can be a station's, though, as in `subway fav add "union sq" union
sq -l 4,5,6`, for your own Union Sq with your lines: names are looked up as favorites
before stations, so `subway union sq` then shows the favorite. `subway fav add` says
so in a note when it saves a new favorite whose name is a station's in full, or a
part of one between `-` or `/` such as `union sq` of 14 St-Union Sq, read as
`subway search` reads it, so `union square` counts too, and how to reach the station
still: by its stop ID, as in `subway R20`. A name that only resembles a station's,
as `work` resembles York St, or is a word of one, as `union`, gets no note.

Nor can a name have characters that don't show as themselves: control characters,
line breaks, bidi controls, invisible characters, such as the zero-width space or a
variation selector where it isn't part of an emoji, and spaces other than the plain
one, such as the no-break space, which would make `home` and a `home` with one look
the same; it's a usage error (exit 2) that names them, and nothing is saved. The
zero-width joiner and non-joiner are fine, as emoji and Persian and Indic words need
them. The invisible characters are those Unicode calls default ignorable, and a few
more that show blank.

`subway fav list` shows where the config file is:

| Platform | Config file |
|---|---|
| macOS and Linux | `~/.config/subway/config.toml`, or `$XDG_CONFIG_HOME/subway/config.toml` if that's set |
| Windows | `%APPDATA%\subway\config.toml` |

macOS uses `~/.config` too, not `~/Library`. The file is TOML, and editing it by hand
is fine; `station` can be a stop ID or a station name, and where several stations could
have the name, the favorite's own `lines` tell which, as [`-l` does](#usage) for a name
you type. `-l` with a favorite never changes its station, only the trains shown there:

```toml
[favorites.home]
station = "L08"
name = "Bedford Av"
lines = ["L"]
direction = "N"                  # N/up/uptown or S/down/downtown; leave it out for both
walk = 6                         # minutes to walk to the platform, like --walk; leave it out for none
```

`lines` takes what `-l` takes, `FX` for the F express included. A line in it that
doesn't exist, such as a typo, is left out, with a warning whenever the favorite is
used and in `subway fav list`; the favorite still works, and one left with no line
shows all of them. A `walk` that isn't a whole number of minutes from 0 to 60, such
as `90` or `"6"`, is ignored, with a warning whenever the favorite's board is shown
without `--walk` and in `subway fav list`. A `direction` other than N/up/uptown or
S/down/downtown (or `both`), such as `"northbound"`, `""` or `1`, is ignored, so the
favorite shows both directions, with a warning whenever the favorite is used without
`-d` and in `subway fav list`. For a favorite of several stations, each of these
warnings says which station it's about, and where one can, gives the command that saves
that station again with everything else it has, such as `subway fav add commute L08 -l L
--walk 6 --append`. In each case, `subway fav add` and `subway fav rm` keep what you
wrote when they rewrite the file.

A favorite can also list several stations, such as the two you choose between on the
way to work, in an array of tables named `stations`, each with the same keys as above,
in the order you want them, and as many as you like:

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

`subway commute` then shows a board for each of its stations, one above the other, in
the list's order, each with its own heading, lines, direction and walking time, all
from one fetch. The alerts for all of them come once, under the last board, at most
four as for one station, with the command that lists them all: `subway alerts
commute`. `-l` and `-d` on the command line apply to every station. `--walk` doesn't,
since each station has its own walking time: with a favorite of several stations, it's
a usage error (exit 2).

`subway fav add <name> <station> --append` adds a station to a favorite, after its
others, with the `-l`, `-d` and `--walk` given, and says which of how many stations it
is; a favorite of one station then lists both. The same station with other lines is
added too, as a board of its own: `subway fav add usq union sq -l L -d up --append`
beside `usq`'s 4, 5 and 6. But if the favorite has the station already with the same
lines (or neither has any), `--append` updates that entry instead: it replaces it in
its place, whole, so its direction and walking time are dropped unless given again.
That's how to change one station's walking time:
`subway fav add commute bedford av -l L -d up --walk 8 --append`. It says whether it
added or replaced the station. A name that fits several stations, one of which is the
favorite's, means that one. Without a favorite of that name, `--append` saves one, as
without it; without `--append`, `subway fav add` replaces the favorite whole, all its
stations included. `subway fav rm <name> --station <station>` removes one station from
a favorite, which keeps the others; it won't remove a favorite's last station, so
remove the favorite with `subway fav rm <name>` instead. If the favorite has the
station more than once, with other lines, it lists them and asks which (exit 2): pick
one with `-l`, as in `subway fav rm usq --station union sq -l L`, giving the lines in
any order, as its board shows them, or `-l ''` for one without lines. A station that
its lines chose, such as Atlantic Av-Barclays Ctr, saved with `atlantic av -l Q`, is
found by those words with or without `-l Q`, or by its stop ID. If the words could mean
several of the favorite's stations, as when it has the L's Atlantic Av too, it lists
those and asks which (exit 2).

A favorite of one station is written in its own table, as above, and one that lists
its stations keeps its list, even of one. If a favorite has both, a `stations` list and
a `station` (or `name`, `lines`, `direction` or `walk`) in its own table, the list wins:
the others are ignored, with a warning whenever the favorite is used and in `subway
fav list`. So is an entry of the list without a `station`, which is left out. A
favorite whose `stations` has no station at all, such as `stations = []`, is skipped,
with a warning when its name is used and in `subway fav list`. So is one whose `station`
isn't text in quotes, such as `station = 5` or `station = ["L08"]`. An entry with neither
`station` nor `stations` is skipped too, with a warning only if it's the [default
favorite](#the-default-favorite).

Each of these warnings says how to fix the favorite: in the file, or by saving it again
with `subway fav add`. If `subway fav add` refuses its name, as it does a command's or a
stop ID, or would replace another favorite named the same in another case, the warning
says to rename it in the file instead, and why.

`walk` belongs to the station: it's how long it takes you to get to that station's
platform. `subway fav list` shows it next to the station, and its JSON in the
station's object. For a favorite of several stations, `subway fav list` lists each
station on a row of its own, with its own walking time, lines and direction.
`subway fav add` with a name that's taken replaces that favorite whole, so
`subway fav add home bedford av` without `--walk` saves `home` without a walking time,
whatever it had before; so does `--walk 0`.

`subway fav add` and `subway fav rm` rewrite the file. They keep everything else in
it as it was, even keys and values in favorites that `subway` doesn't read or can't
use, but not comments, and they write it in their own layout: everything but the
favorites first, such as `[settings]` and tables a later release reads, wherever it
was in the file, with its keys in alphabetical order; then each favorite, with its
`station`, `name`, `lines`, `direction` and `walk` first, then any other keys, and
then its list of stations, each written the same way. In the rare
case where the file wouldn't read the same written that way, would grow many times
bigger, or has a `favorites` that isn't a table of favorites, they leave it as it was
and say why.

Each favorite is a table of its own in `favorites`, as above. If `favorites` isn't a
table, as with `favorites = 3`, `favorites = ["home"]` or `[[favorites]]` (an easy
slip beside `[[favorites.commute.stations]]`), none of the favorites in the file can
be read. Showing a station's trains or alerts, `subway` alone with a default
favorite, `subway fav list`, and `subway fav rm` and `subway fav default` with a
favorite's name, then say so in a note on stderr, with how a favorite should look: a
table of its own, named in its header (`[favorites.home]`). `subway fav list` says
there are none to list rather than none yet. A favorite's name then matches no
station, and the default can't be shown, each pointing back to the note; `subway fav
rm` and `subway fav default` find no favorite of that name. The rest of the file,
`[settings]` included, still applies.

If the file isn't valid TOML, or can't be read, `subway` says where the problem is.
Showing a station's trains or alerts, or following a train, then carries on without
favorites or [settings](#settings), while `subway fav` stops, so it never overwrites
a file it couldn't read. Since the file may name a [default
favorite](#the-default-favorite), `subway` alone says what's wrong with it too, and
exits 2, rather than print the help.

### The default favorite

Most runs are for the same station, so one favorite can be the default:

```sh
subway fav default home          # make home the default (any case: Home works too)
subway                           # the board for home
subway -d up                     # options apply to it, as in `subway home -d up`
subway --json                    # and so on: -w, -l, --window, --no-alerts
subway fav default --clear       # no default: `subway` alone prints the help again
```

The default is kept in the config file's [`[settings]`](#settings) table, as
`default = "home"`, and `subway fav list` marks it with `(default)`. `subway fav
default` rewrites the file as `subway fav add` does, keeping everything else in it
but comments. A name that isn't a favorite is an error, as with `subway fav rm`, and
so is a favorite hidden by a command or a stop ID, which `subway` alone couldn't
show. Removing the default favorite with `subway fav rm` clears the default too, with
a note.

If the default names a favorite that isn't there, as after editing the file by hand,
`subway` alone says so and how to fix it, and `subway fav list` notes it; so does
`subway` alone for a default hidden by a command or a stop ID. If the favorite is there
but skipped, as with `stations = []`, both say why, and so does `subway fav default`
with its name. The default only stands
in for a station on the board: `subway alerts` without a station is still the whole
system.

## Settings

The config file can also change the defaults of some of `subway <station>`'s options,
in a `[settings]` table; `alerts` applies to `subway follow` too, and `interval` to
`subway follow --watch`:

```toml
[settings]
window = 20        # minutes ahead, like --window (1 to 90)
interval = 15      # seconds between refreshes with --watch, like --interval (10 or more)
alerts = false     # like --no-alerts
default = "home"   # the favorite `subway` alone shows; see "The default favorite"
```

Each is optional. The command line comes first, then the favorite, for what a
favorite saves (its lines, direction and walking time), then `[settings]`, then the
built-in default. So with `alerts = false`, `subway union sq --alerts` shows the alerts
anyway, and `--window 45` looks 45 minutes ahead whatever `window` says.

Settings are read as leniently as favorites. A key that isn't a setting, a value of
the wrong type (`window = "20"`, `default = 3`) or one out of range (`window = 200`)
gets a note on stderr naming it, every time you run `subway <station>` or `subway
follow` (once, with `--watch`), and the built-in default applies until it's fixed; the
other settings still apply. A `default` that isn't a name in quotes means there's no
default favorite: `subway` alone then gives the note, and says there's no default,
rather than print the help. With `--json`, the notes are in the JSON's `warnings.notes`
too.

`subway fav add`, `subway fav rm` and `subway fav default` keep the `[settings]` table
when they rewrite the file, as they keep everything else, but not comments: the ones
in the example above go the first time a favorite is saved or removed, or the default
set. They also move it above the favorites, wherever it was in the file, with its
keys in alphabetical order.

## Watch mode

`subway <station> --watch` (or `-w`) redraws the board in place every 30 seconds, or
every `--interval` seconds (10 or more), or as often as the `interval`
[setting](#settings) says, until you press Ctrl-C, which leaves the last
board on the screen. Alerts are refreshed every 2½ minutes rather than every time.
Ctrl-Z suspends it as usual, and `fg` brings the board back.

If the MTA's feeds can't be reached for a while, the board keeps counting down from
the last data that loaded, says so, and tries again on the next refresh. When the
output isn't a terminal, each new board is printed after the last one instead of
replacing it. So it is in the old Windows console window, which can't redraw in
place; Windows Terminal can. On Windows, the board leaves the console's last column
empty while watching, since a line that fills a whole row would take two.

A favorite of several stations shows all its boards on every refresh; if they don't
fit the terminal's height, the frame is cut at the bottom, as a long board is.

With `--json`, watch mode prints a line of JSON for each refresh instead; see
[JSON output](#json-output).

### The bell

`--bell 5` rings the terminal's bell when a train on the board gets to 5 minutes
away, so you can watch the board in another window and still know when it's time to
go. It rings once per train: a prediction that goes from 5 to 6 and back to 5
doesn't ring again, and the next train rings when it gets there. A train that's
already that close when you start watching rings at once.

With a walking time, from `--walk` or the favorite, the minutes count from when you
have to leave: `--walk 6 --bell 2` rings when a train is 8 minutes away, and a train
you can no longer walk to in time, under 6 minutes, doesn't ring. A train marked `?`,
which may not come, doesn't ring either, unless it's no longer marked and still
within reach. A train the MTA's data gives no trip ID can't be told apart from one
refresh to the next, so it never rings; nearly all have one. The bell looks as far
ahead as it needs, so `--walk 30 --bell 5` rings for a train 35 minutes away even
though the board shows the next 30.

It needs one direction, from `-d` or the favorite, since a bell for either platform
helps no one: without one it's a usage error (exit 2). At the end of a line, where
the board shows one direction, that's the one it rings for. `-l` narrows which trains
count. For a favorite of several stations, every station needs a direction, from
`-d` for all of them or saved for each; each counts its own walking time, and a train
rings once, at whichever station it first comes within reach of. `--bell` works only
with `--watch`, takes 1 to 60 minutes, and can't be used with `--json`.

A train stays within reach for one minute more than the bell's minutes, as the board
rounds minutes down, so it can come and go between two refreshes that are further
apart: with `--bell 1`, refreshes 3 minutes apart can miss it. On a terminal, `subway`
says so, in a note on stderr, when `--interval` (or the `interval` setting) is longer
than that.

On a terminal, a line under the trains says where the bell stands, so you can tell
it's working even with the sound off. Before it rings, it counts down to the train
that will ring it, `Bell in 4 min, for the 6 to Pelham Bay Park`, or, with no train
coming within reach as far ahead as the bell looks (the board's window, or further
with a long walk), says it's set, `Bell set for 5 min, counting your 6 min walk`;
both dim. Once it has rung, it says so, in bold: `Bell rang just now! The 6 to
Pelham Bay Park is due in 5 min`, then `Bell rang 2 min ago! …`, down to `is due
now` while the board shows the train as `now`, and once it has left, `Bell rang 8
min ago! That train has left. Next bell in 6 min.`, the last part only if another
train will ring it. When several trains ring at once, it names the soonest still
coming, and once they've all left, says `Those trains have left.` For a favorite of several stations, the line names the train's station too
(`Bell in 4 min, for the 6 to Pelham Bay Park at 14 St-Union Sq`, `… is due at 14
St-Union Sq in 3 min`), and comes once, under the last board.

The bell is written only when the output is a terminal, never into a pipe or a file,
and the line is left out there too.
What it does is the terminal's choice: a sound, a flash, a notification or a mark on
the window. iTerm2 can post a notification; Windows Terminal can play a sound or
flash the window or its taskbar button; tmux marks the window the bell rang in, and
by default passes the bell on to the terminal it runs in. Some terminals do nothing
unless their settings say otherwise: if you hear nothing, look for the bell in your
terminal's settings.

`subway follow --watch` [follows a train](#following-a-train) the same way, its alerts
refreshed as seldom, and ends by itself when the train's trip does.

## JSON output

`--json` makes `subway show` (`subway <station>`), `subway alerts`, `subway follow`,
`subway search` and `subway fav list` print JSON instead of a board, a trip, a list or
a table, for scripts,
status bars and launchers, which can't rely on text whose layout changes with the
terminal's width:

- The output is one JSON object on one line, without colors, the same whatever the
  terminal's width.
- With `--watch`, there's one object per refresh, each on a line of its own
  ([JSON Lines](https://jsonlines.org/)), never redrawn in place, even on a terminal.
  Ctrl-C still ends it with exit code 0, after the line being written.
- Notes that `subway` writes to stderr, such as a favorite naming a line that doesn't
  exist, are also in the JSON, so scripts don't need to read stderr.
- Errors are unchanged: text on stderr, with the same [exit codes](#exit-codes), and
  nothing on stdout. A name that matches several stations is still exit 2, so scripts
  should use stop IDs, which `subway search` gives.
- Text from the MTA's feeds is checked as it is for the board: control characters,
  bidi controls and invisible characters such as zero-width spaces are removed from
  alert text, which is cut to a sensible length, and a route or trip ID that isn't a
  few printable ASCII characters isn't used. Any control, bidi or invisible character
  left in a string is escaped too (`\u001b`, `\u200b`), so the JSON is safe to print
  on a terminal.

The JSON is part of `subway`'s public interface, as the command line is. Every object
has `schema`, the format's version, now `1`. New fields can be added without changing
it, so ignore fields you don't know. Removing or renaming a field, or changing what one
means, raises it, with a note in the [changelog](CHANGELOG.md). A field with no value
is `null`, never left out.

Times are [RFC 3339](https://www.rfc-editor.org/rfc/rfc3339), to the second, in New
York time with New York's offset at that time, such as `2026-11-14T11:24:24-05:00`.

### Stations

A station is an object with these fields:

| Field | Meaning |
|---|---|
| `name` | Its name, such as `"14 St-Union Sq"` |
| `stop_ids` | Its platforms' stop IDs, such as `["R20", "L03", "635"]`. The first is the one the text output shows; any of them names the station in a command. |
| `lines` | The lines that normally stop there, as riders name them: `["N", "Q", "R", "W", "L", "4", "5", "6"]` |
| `borough` | Its borough: `"Manhattan"`, `"Brooklyn"`, `"Queens"`, `"Bronx"` or `"Staten Island"` |

### Alerts

An alert, in the `alerts` of `subway show --json` and `subway alerts --json`, is an
object with these fields:

| Field | Meaning |
|---|---|
| `kind` | The MTA's kind of alert, such as `"Delays"` or `"Planned - Stops Skipped"` |
| `urgent` | Whether it's about something going wrong, such as delays or a suspension (⚠ on the board), rather than planned work or a notice (•). It may not have started yet: see `starts`. |
| `group` | `"here"` if it names the station, `"line"` if it covers a whole line, `"elsewhere"` if it's about other stops on the lines; for a followed train, see [`subway follow --json`](#subway-follow---json). `null` in the lists that aren't grouped: the disruptions across the system that `subway alerts` lists without a station or lines, and the alerts coming up (`--upcoming`). |
| `routes` | The lines it names, such as `["E", "F", "R"]` |
| `header` | Its one-line summary, with lines written as `[6]` |
| `starts` | When it starts, if it hasn't started yet but starts soon, as the text's dimmed `from 12:01 PM`. `null` whenever it's in effect, even if another of its periods starts soon, for which the text still says `from …`. In the alerts coming up (`--upcoming`), when it next starts, never `null`. |
| `when` | The MTA's own words for when it applies, such as `"Nov 14 - 15, Sat and Sun, days and evenings"`, or `null` if it gives none. The text shows them only for alerts that aren't urgent and don't start soon, but they're here whenever the MTA gives them. |
| `description` | Its details, as `subway alerts` shows them under it, with lines written as `[6]` and paragraphs separated by `\n`, or `null` if it has none |

### `subway show --json`

```
$ subway bedford av -d up --window 4 --json
{"schema":1,"station":{"name":"Bedford Av","stop_ids":["L08"],"lines":["L"],"borough":"Brooklyn"},"updated":"2026-11-14T11:23:55-05:00","walk":null,"directions":[{"direction":"N","label":"Manhattan","service_change":false,"arrivals":[{"line":"L","express":false,"headsign":"8 Av","stop_id":"L08N","trip_id":"065600_L..N","time":"2026-11-14T11:24:24-05:00","minutes":0,"catchable":true,"likely_ghost":false},{"line":"L","express":false,"headsign":"8 Av","stop_id":"L08N","trip_id":"066200_L..N","time":"2026-11-14T11:27:40-05:00","minutes":3,"catchable":true,"likely_ghost":false}],"next":null}],"boards":[{"station":{"name":"Bedford Av","stop_ids":["L08"],"lines":["L"],"borough":"Brooklyn"},"walk":null,"directions":[{"direction":"N","label":"Manhattan","service_change":false,"arrivals":[{"line":"L","express":false,"headsign":"8 Av","stop_id":"L08N","trip_id":"065600_L..N","time":"2026-11-14T11:24:24-05:00","minutes":0,"catchable":true,"likely_ghost":false},{"line":"L","express":false,"headsign":"8 Av","stop_id":"L08N","trip_id":"066200_L..N","time":"2026-11-14T11:27:40-05:00","minutes":3,"catchable":true,"likely_ghost":false}],"next":null}]}],"alerts":[],"warnings":{"stale_minutes":null,"failed_feeds":[],"notes":[]}}
```

| Field | Meaning |
|---|---|
| `schema` | `1` |
| `station` | The [station](#stations), or for a favorite of several stations, the first |
| `updated` | The time the board is for, which the minutes count from |
| `walk` | The walking time to the station's platform, in minutes, from `1` to `60`, which the board's header says (`6 min walk`) and which trains are `catchable` by: the one given with `--walk`, or else saved with the favorite, the default favorite included. For a favorite of several stations, the first station's. `null` without one, or with `--walk 0` or a saved `walk = 0`, which dim nothing. |
| `boards` | Each station's board, in order: one for a station, one for each of a favorite's stations. Each is an object with the station's `station`, `walk` and `directions`, as described here, each station with its own walking time, `null` for one without; the first is also the board's own `station`, `walk` and `directions`. |
| `directions` | The directions the board shows, or for a favorite of several stations, the first board's, north before south: both, or the one `-d` or the favorite asks for. At a terminal, the onward side, where no train goes, is left out. When the board shows no direction but names the next train (`No trains in the next 1 min · next in 3 min`), as for a line that only stops at the station when rerouted, it's that train's direction, with `arrivals` empty and the train in `next`. Empty when the board names no train at all: when none of the lines asked for (with `-l` or by the favorite) stop at the station and none of their trains is due there, or with `-d` towards a terminal's onward side. |
| `directions[].direction` | `"N"` or `"S"`: the MTA's railroad direction, as with `-d` (↑ and ↓ on the board) |
| `directions[].label` | What the platform signs say for that direction, as the board's heading: `"Uptown & Queens · 8 Av · Uptown & The Bronx"`. Where the signs say nothing but trains still go that way, `"Northbound"` or `"Southbound"`. |
| `directions[].service_change` | `true` when an alert at the station changes service that way now, such as trains skipping it, which the board marks with ⚠ after the heading; otherwise `false`. A direction listed only for its `next` train has no heading on the board, so no ⚠, but still says so here. |
| `directions[].arrivals` | The trains due within the window (`--window`), soonest first, as the board lists them; may be empty |
| `directions[].next` | When `arrivals` is empty, the first train after the window, if the MTA's data has one in the next three hours: the one the board names in `next in 52 min`. Otherwise `null`. |
| `alerts` | The service alerts for the station and the lines on the board, or for all of a favorite's stations, each once, all of them rather than the board's first four: at the station first, then along whole lines, then elsewhere on the lines, urgent ones first in each. As on the board, they include alerts that haven't started yet but start soon (see `starts`). `null` with `--no-alerts` (or `alerts = false` in the [settings](#settings)), or when the alerts couldn't be loaded (see `failed_feeds`); with `jq`, `(.alerts // [])[]` reads either as no alerts. |
| `warnings.stale_minutes` | How many whole minutes old the MTA's data is, when that's over two minutes and the board warns about it; otherwise `null` |
| `warnings.failed_feeds` | The feeds that couldn't be loaded on this refresh, as described below; empty when all loaded |
| `warnings.notes` | The notes written to stderr, without `Note:`, such as that the config file was skipped, that its favorites can't be read because `favorites` isn't a table, that a favorite is hidden by a command or a stop ID, names a line that doesn't exist, has a `direction` that can't be read or has a `walk` out of range, or that a [setting](#settings) is left out |

A train, in `arrivals` or `next`:

| Field | Meaning |
|---|---|
| `line` | The line, as riders name it (`"6"`, `"S"`, `"SIR"`), or `null` if the MTA's data names a route that isn't one (`?` on the board) |
| `express` | Whether it runs as its line's express (◆ on the board), such as the 6 express |
| `headsign` | Where it's going, such as `"8 Av"`, or `null` if neither the MTA's schedule nor the train's last stop says (`?` on the board) |
| `stop_id` | The platform and direction it arrives at, such as `"L08N"` |
| `trip_id` | The MTA's ID for its trip, which normally stays the same from one refresh to the next, such as `"063100_6..S01R"`, as `--trips` shows it. `null` if the data has none, or one that isn't 1 to 64 printable ASCII characters (`!` to `~`), which `subway` doesn't trust. |
| `time` | When it's predicted to arrive |
| `minutes` | Whole minutes until then, rounded down as on the board's rows: `0` is the board's `now`. The board's `next in 52 min` rounds up instead, so for `next` it can say a minute more. |
| `catchable` | Whether you can walk to it in time: `true` when `minutes` is at least the walking time given with `--walk` or saved with the favorite, `false` for the trains the board dims for it. For `next` too, which the board doesn't mark, as its `next in 52 min` is dimmed anyway; there `minutes`, and so `catchable`, is rounded down, while the board's `next in 52 min` rounds up. Always `true` without a walking time, or with `--walk 0`, even for a train due `now`. |
| `likely_ghost` | `true` when the train hasn't left its first stop on time, so it may not come, which the board marks with `?` (`9?`, `next in 52 min?`): it's still at its first stop 5 minutes after it was due to leave there with no train assigned to it, or 10 minutes after in any case, counting by the time the MTA's data is from. Otherwise `false`. For `next` too. It says nothing about `catchable`: a likely ghost can be either. |

A failed feed, in `failed_feeds`:

| Field | Meaning |
|---|---|
| `feed` | Which: a trip feed's name, `"gtfs"`, `"gtfs-ace"`, `"gtfs-bdfm"`, `"gtfs-g"`, `"gtfs-jz"`, `"gtfs-nqrw"`, `"gtfs-l"` or `"gtfs-si"`, or `"alerts"` for the service alerts |
| `lines` | The lines a trip feed carries, such as `["A", "C", "E"]`; empty for the alerts |
| `reason` | Why, in a few words, as the board says it: `"timed out"`, `"HTTP 503"`, `"bad data"`, `"no connection"`, and so on. It's text for people, which may change in any release, so show it but don't match on it. |

If no trip feed loads, there's no board: `subway` says why on stderr and exits 1. In
watch mode, once a board has been shown, a refresh where none loads still prints one,
with the trains from the last data that did, counted from the new `updated`. Every
feed is then in `failed_feeds`, and `stale_minutes` says how old the data is once
that's over two minutes.

### `subway alerts --json`

```
$ subway alerts -l E --json
{"schema":1,"station":null,"stations":null,"lines":["E"],"direction":null,"updated":"2026-11-14T11:23:55-05:00","days":null,"alerts":[{"kind":"Delays","urgent":true,"group":"line","routes":["E","F","R"],"header":"Downtown [E][F][R] trains are running with delays while we conduct track maintenance in Queens.","starts":null,"when":null,"description":null},{"kind":"Station Notice","urgent":false,"group":"elsewhere","routes":["E","F"],"header":"Enter 5 Av/53 St [E][F] Station at 5 Av only Madison Av entrance will be exit only","starts":null,"when":"Through 2026","description":"What's happening?\nWe're replacing escalators"}],"warnings":{"notes":[]}}
```

| Field | Meaning |
|---|---|
| `schema` | `1` |
| `station` | For a station or favorite, the [station](#stations), or for a favorite of several stations, the first; otherwise `null` |
| `stations` | For a station or favorite, its [stations](#stations), in order: one for a station, each of a favorite's. `null` otherwise. |
| `lines` | The lines the alerts are for, as alerts name them (`"F"` for both `F` and `FX`): those given with `-l` or saved with the favorite, or else all of the station's; for a favorite of several stations, those of all of them. `null` for the disruptions across the system. |
| `direction` | `"N"` or `"S"`: the one direction the alerts are for, given with `-d` or saved with the favorite, if every station has it. `null` for both, for stations of a favorite with different directions, and for the disruptions across the system. |
| `updated` | The time the list is for: it has the alerts in effect then, and those that start soon after. With `--upcoming`, those that start after it and within `days` days, but aren't in effect then. |
| `days` | With `--upcoming`, how many days ahead the list looks, from `1` to `30` (`--days`, `7` by default); `null` without it |
| `alerts` | The [alerts](#alerts), all of them in full and in the same order as `subway alerts` lists them. For a station, those at the station (`group` `"here"`), then along whole lines (`"line"`), then elsewhere on its lines (`"elsewhere"`); for lines alone, along the whole lines, then planned work and station changes elsewhere on them; without a station or lines, the delays and other disruptions in effect across the system now, with `group` `null`. Urgent ones come first in each group. Empty when there are none (`No current alerts.`). With `--upcoming`, the alerts coming up instead, in order of when they next start. |
| `warnings.notes` | The notes written to stderr, without `Note:`, such as that the config file was skipped, that its favorites can't be read because `favorites` isn't a table, or that a favorite is hidden by a command or a stop ID, names a line that doesn't exist or has a `direction` that can't be read |

So `station` and `stations` are set for a station or favorite, `lines` alone for lines
given with `-l`, and none of them for the disruptions across the system. If the alerts can't be
loaded, `subway alerts` says why on stderr and exits 1, with `--json` too.

With `--upcoming`, the object is the same, but for the alerts coming up: `days` says
how many days ahead the list looks, and `alerts` has the alerts the text lists, in
the same order, each with `starts` set to when it next starts and `group` `null`:

```
$ subway alerts -l 2 -d up --upcoming --json
{"schema":1,"station":null,"stations":null,"lines":["2"],"direction":"N","updated":"2026-11-14T11:23:55-05:00","days":7,"alerts":[{"kind":"Reduced Service","urgent":false,"group":null,"routes":["2"],"header":"[2] runs approximately every 15 minutes","starts":"2026-11-15T07:45:00-05:00","when":"Nov 15, Sunday, 7:45 AM to 10:00 AM","description":"[2] operates on a modified schedule because trains are running on a single track at 3 Av-149 St.\nWhat's happening?\nTrack maintenance"}],"warnings":{"notes":[]}}
```

`lines` and `direction` are `null` for the alerts coming up across the whole system,
as for the disruptions.

### `subway follow --json`

```
$ subway follow union sq -l L -d up --json
{"schema":1,"updated":"2026-11-14T11:23:55-05:00","station":{"name":"14 St-Union Sq","stop_ids":["R20","L03","635"],"lines":["N","Q","R","W","L","4","5","6"],"borough":"Manhattan"},"trip":{"trip_id":"065150_L..N","line":"L","express":false,"direction":"N","headsign":"8 Av","rerouted_from":null,"position":"on_the_way","passed":[{"stop_id":"L08N","name":"Bedford Av","left_at":null},{"stop_id":"L06N","name":"1 Av","left_at":null}],"stops":[{"stop_id":"L05N","name":"3 Av","time":"2026-11-14T11:24:33-05:00","minutes":0,"picked":false},{"stop_id":"L03N","name":"14 St-Union Sq","time":"2026-11-14T11:26:33-05:00","minutes":2,"picked":true},{"stop_id":"L02N","name":"6 Av","time":"2026-11-14T11:28:03-05:00","minutes":4,"picked":false},{"stop_id":"L01N","name":"8 Av","time":"2026-11-14T11:30:33-05:00","minutes":6,"picked":false}],"assigned":true,"likely_ghost":false},"status":"running","missing_since":null,"successor_of":null,"next_at_station":{"trip_id":"065600_L..N","time":"2026-11-14T11:30:54-05:00","minutes":6,"likely_ghost":false,"assigned":true},"alerts":[],"warnings":{"stale_minutes":null,"failed_feeds":[],"notes":[]}}
```

| Field | Meaning |
|---|---|
| `schema` | `1` |
| `updated` | The time the trip is for, which the minutes count from |
| `station` | The [station](#stations) the train was picked at, or given before `--trip`; `null` for a trip given with `--trip` alone |
| `trip.trip_id` | The MTA's ID for the trip, as `--trip` takes it |
| `trip.line` | The line, as riders name it, or `null` if the MTA's data names a route that isn't one (`?` in the text) |
| `trip.express` | Whether it runs as its line's express |
| `trip.direction` | `"N"` or `"S"`, the railroad direction, as with `-d`; `null` if its stops don't say |
| `trip.headsign` | Where it's going, or `null` if nothing says (`?` in the text) |
| `trip.rerouted_from` | Where the trip normally goes, such as `"Far Rockaway-Mott Av"`, if the MTA has sent its train somewhere else, as the text warns; otherwise `null` |
| `trip.position` | Where the train is, as the MTA reports it: `"at_stop"`, stopped at the first of `stops`; `"on_the_way"` to it; or `"not_started"`, if that's the trip's first stop and the train has yet to leave it. `null` when the MTA's data doesn't say, so nothing is claimed either way. A trip that no train is assigned to is only ever `"not_started"`, or `null` if its schedule had left the first stop when the trip was found: any position the data gives for it is the schedule's, not a train's. For a trip that isn't `"running"`, as last reported. |
| `trip.passed` | The stops the train has left, as far as they're known, in the order it left them; may be empty. The MTA's data drops a stop once the train leaves it, so they're the ones `--watch` saw go, and those worked out, when the train was first found, from the trains behind it on the same line. Empty while no train is assigned to the trip. |
| `trip.passed[].stop_id`, `trip.passed[].name` | As for `trip.stops` |
| `trip.passed[].left_at` | When it left, by the MTA's data, to within a refresh, if `--watch` saw it go; `null` if not: if it was worked out from the trains behind, if the train hadn't been seen for more than 90 seconds, as after a laptop sleeps, the feeds can't be reached or with a longer `--interval`, or if more than two stops went at once |
| `trip.stops` | The stops still ahead of it, the one it's at included, in the order it reaches them, as the MTA's data lists them. One without a predicted time isn't there, as 8 Av on the L at night: `headsign` still says it. While no train is assigned to the trip, `--watch` keeps the stops the data drops from the top once their time has passed, with the times they had, as no train has made them |
| `trip.stops[].stop_id` | The stop's ID with its direction, such as `"L08N"` |
| `trip.stops[].name` | The stop's name. Points on the track that the MTA's data lists beside the stations, where trains don't stop for riders, are left out |
| `trip.stops[].time` | When the train is predicted there, as the MTA's data has it, but for the last stop of a Staten Island Railway train that the data puts a whole run away, such as 42 minutes, however close it is: that's worked out from the stop before |
| `trip.stops[].minutes` | Whole minutes until then, rounded down and never below `0`. They're from the MTA's times as they are: `0` for every stop whose time has passed, and sometimes fewer than at a stop before it. For a train that's late for the first thing it does next, the text counts the stops after that from now instead, so it can have more (`3+`), and it leaves out minutes that can't be right |
| `trip.stops[].picked` | `true` for a stop at the station the train was picked at, the text's `your stop`; otherwise `false`. The train being there is `position`'s to say. |
| `trip.assigned` | Whether a train is assigned to the trip, as the MTA's data says: `false` gets the text's warning that none is yet. `null` when nothing in the trip's feed says which trips have one. |
| `trip.likely_ghost` | `true` when the train hasn't left its first stop on time, so it may not come, as for a board's [`likely_ghost`](#subway-show---json); otherwise `false` |
| `status` | What became of the trip, as of `updated`: `"running"`, in the MTA's data; `"missing"`, not in it for now, so `trip` is as last seen; `"ended"`, gone, and last seen with one or two stops to go, with its last stop due no more than 2 minutes after that, or since, within 5 minutes; `"lost"`, gone over 5 minutes without a train found to continue it; or `"rerouted"`, in the MTA's data, but sent where it won't stop at `station` any more. Only `--watch` finds a trip anything but `"running"`, and ends after `"ended"`, `"lost"` or `"rerouted"`. |
| `missing_since` | When the trip was last in the MTA's data, unless it's `"running"`; then `null` |
| `successor_of` | With `--watch`, when the trip followed was found under another ID than before: an object with that `trip_id`, and `matched_by`, `"base_id"` if it's the same trip renamed, or `"continuity"` if it's a train continuing it. Otherwise `null`. |
| `next_at_station` | The next train due at `station` on the same line, going the same way, as the text says when it is (see [The next train](#following-a-train)), so that a script can follow it instead: an object with its `trip_id`, as `--trip` takes it; `time`, when it's due at the station, as the MTA's data has it; `minutes`, whole minutes until then, rounded down and never below `0`, as for `trip.stops`, while the text counts a train that's late from now, and so can say more; `likely_ghost`, as for a board's [`likely_ghost`](#subway-show---json); and `assigned`, as for `trip.assigned`: `false` is what the text's `?` says too, for a trip that no train is assigned to yet. `null` with `--trip` alone, which has no station, when the MTA's data lists none, or when the line's feed couldn't be loaded. It's worked out again at each refresh with `--watch`, which never follows it by itself. |
| `alerts` | The service alerts for the train's line and direction, each an [alert](#alerts) as in the board's JSON, all of them rather than the text's first four. `group` is `"here"` for one at a stop ahead of the train, or for a service change under way at a stop it passes by; `"line"` for one along the whole line; `"elsewhere"` for any other, such as one about stops behind it. `null` with `--no-alerts` (or `alerts = false` in the [settings](#settings)), or when the alerts couldn't be loaded (see `failed_feeds`). |
| `warnings.stale_minutes` | How many whole minutes old the MTA's data is in the feed the train is in, when that's over two minutes and the text warns about it; otherwise `null` |
| `warnings.failed_feeds` | Every feed that couldn't be loaded, the alerts' included, as for [`subway show --json`](#subway-show---json), not just the one the train is in, as in the text; empty when all loaded |
| `warnings.notes` | The notes written to stderr, without `Note:`, as for [`subway show --json`](#subway-show---json): about the config file, its settings, a favorite hidden by a command or a stop ID, or the favorite followed |

### `subway search --json`

```
$ subway search 86 st lex --json
{"schema":1,"stations":[{"name":"86 St","stop_ids":["626"],"lines":["4","5","6"],"borough":"Manhattan","accessibility":{"access":"north_only","platforms":[{"stop_id":"626","lines":["4","5","6"],"access":"north_only","northbound":true,"southbound":false,"notes":"Uptown local only"}]}},{"name":"86 St","stop_ids":["N10"],"lines":["N"],"borough":"Brooklyn","accessibility":{"access":"no","platforms":[{"stop_id":"N10","lines":["N"],"access":"no","northbound":false,"southbound":false,"notes":null}]}},{"name":"86 St","stop_ids":["A20"],"lines":["C","B"],"borough":"Manhattan","accessibility":{"access":"no","platforms":[{"stop_id":"A20","lines":["C","B"],"access":"no","northbound":false,"southbound":false,"notes":null}]}}],"warnings":{"notes":["accessibility shows how each station was built. subway can't see elevator or escalator outages yet, so an elevator may be out of service. Check https://www.mta.info/elevator-escalator-status before you travel."]}}
```

| Field | Meaning |
|---|---|
| `schema` | `1` |
| `stations` | The [stations](#stations) that match, best first, as the table lists them: up to 10, and with `--accessible`, only those accessible on at least one line. Never empty: when nothing matches, `subway` says so on stderr and exits 1. |
| `stations[].accessibility` | How [accessible](#accessibility) the station is, from the MTA's station data |
| `stations[].accessibility.access` | The whole station's accessibility, as the table's Access column says it: `"accessible"`, `"north_only"` (the table's `↑ only`), `"south_only"` (`↓ only`), `"partial"` or `"no"`. `"partial"` too when its platforms differ, which the table spells out line by line. `null` if the MTA's data doesn't say for some platform. |
| `stations[].accessibility.platforms` | Each platform, in the order of `stop_ids` |
| `stations[].accessibility.platforms[].stop_id` | The platform's stop ID |
| `stations[].accessibility.platforms[].lines` | The lines that normally stop there, such as `["4", "5", "6"]` |
| `stations[].accessibility.platforms[].access` | The platform's accessibility, as for the station: `"partial"` here means partly accessible in a way the MTA's data doesn't spell out. `null` if the MTA's data doesn't say. |
| `stations[].accessibility.platforms[].northbound`, `southbound` | Whether it's accessible for trains going railroad north (the board's ↑) or south (↓), as the MTA's data says; `null` if it doesn't. `access` goes by the MTA's overall value for the platform, and these only say which way a platform accessible one way only is. |
| `stations[].accessibility.platforms[].notes` | The MTA's note on which way a platform accessible one way only is accessible, such as `"Uptown local only"`, or `null` if there's none |
| `warnings.notes` | The notes written to stderr, without `Note:`: always the one that accessibility shows how each station was built, not which elevators are out of service |

### `subway fav list --json`

```
$ subway fav list --json
{"schema":1,"config_file":"/home/me/.config/subway/config.toml","favorites":[{"name":"home","station":{"name":"Bedford Av","stop_id":"L08","walk":6},"lines":[],"unknown_lines":[],"direction":"N","default":true,"stations":[{"station":{"name":"Bedford Av","stop_id":"L08","walk":6},"lines":[],"unknown_lines":[],"direction":"N"}]},{"name":"work","station":{"name":"14 St-Union Sq","stop_id":"R20","walk":null},"lines":["4","5","6"],"unknown_lines":[],"direction":null,"default":false,"stations":[{"station":{"name":"14 St-Union Sq","stop_id":"R20","walk":null},"lines":["4","5","6"],"unknown_lines":[],"direction":null}]}],"warnings":{"notes":[]}}
```

| Field | Meaning |
|---|---|
| `schema` | `1` |
| `config_file` | Where the config file is, as `subway fav list` shows it under the table, even before the file exists. In a path that isn't valid Unicode, what isn't is replaced by `�`. |
| `favorites` | The favorites, sorted by name; empty when there are none yet, when all of them are skipped or none can be read because `favorites` isn't a table, which the notes say |
| `favorites[].name` | Its name, in lowercase, as in `subway home` |
| `favorites[].station` | The station as the config file saves it, or for a favorite of several stations, the first. It isn't a [station](#stations) object like the others, since `subway fav list` doesn't look it up; `subway <favorite> --json` gives the full station, with its board. |
| `favorites[].station.name` | The station's name, as saved with the favorite. For a favorite edited by hand without one, the name of the station its stop ID names, or when the file gives the station by name rather than by stop ID, that name as written, such as `"bedford av"`. |
| `favorites[].station.stop_id` | The stop ID the favorite is saved with, such as `"L08"`, which names the station in any command. `null` when the file gives the station by name, which is only looked up when the favorite is used. |
| `favorites[].station.walk` | How many minutes it takes to walk to the station's platform, as saved with `--walk`, from `0` to `60`. `null` when it's saved without one, or the file's `walk` isn't valid, which a note warns about. |
| `favorites[].lines` | The lines it shows, as `-l` takes them, such as `["4", "5", "6"]`, or `["FX"]` for the F express. Empty for every line: when it's saved without lines, or none of those saved exists. |
| `favorites[].unknown_lines` | The lines saved with it that don't exist, such as a typo in a file edited by hand, which it leaves out, with a note; otherwise empty |
| `favorites[].direction` | `"N"` or `"S"`: the one direction it shows. `null` for both, as when the file's `direction` can't be read, which a note warns about. |
| `favorites[].default` | `true` for the [default favorite](#the-default-favorite), which `subway` alone shows; `false` for the others, and for all of them when there's no default, or it names no favorite |
| `favorites[].stations` | Its stations, in order, one for a favorite of one station, each an object with `station`, `lines`, `unknown_lines` and `direction` as above: its own walking time, lines and direction. A favorite's own `station`, `lines`, `unknown_lines` and `direction` are its first station's. |
| `warnings.notes` | The notes written to stderr, without `Note:`: if the favorites can't be read because `favorites` isn't a table, only the one saying so; otherwise one for each favorite hidden by a command or a stop ID, then for each favorite, one if it has a station in its own table that its list of stations overrides, one if its list has entries without a station, and for each station, one if it names lines that don't exist, one if its `direction` can't be read and one if its `walk` isn't valid; then one for each favorite skipped because its list has no station, its `station` isn't text, or it's the default and has neither, then one if the default names no favorite, or one that's skipped |

If the config file isn't valid TOML or can't be read, `subway fav list` says so on
stderr and exits 1, with `--json` too.

Favorites' names, stations and lines come as written in the config file. Like all
strings in the JSON, they have their control, bidi and invisible characters escaped,
but they aren't cleaned as the MTA's text is, so a script that prints the decoded
values as they are prints whatever the file holds.

## Colors and width

- Colors are used only when the output is a terminal, and never when `NO_COLOR` is set
  to anything but an empty string. Without them, dimmed times, such as those of
  trains you can't [walk](#reading-the-board) to in time, look like the others; the
  header still says the walking time, as `6 min walk`, and a train that may not come
  still has its `?`.
- Terminals that set `COLORTERM` to `truecolor` or `24bit` get the lines' exact
  colors, and so does Windows Terminal. Others get the nearest of the standard 256
  colors.
- The board fits the terminal's width, down to 40 columns. When the output isn't a
  terminal, it uses `COLUMNS` if that's set (`COLUMNS=100 subway union sq > board.txt`),
  otherwise the width of the terminal you're running it in, otherwise 80 columns. So
  `subway union sq | less` still fits your screen.
- On Windows, use Windows Terminal: the board's symbols (↑ ↓ ⚠ ◆) may not display in
  the old console window.

## Shell completions and the man page

`subway completions <shell>` prints a completion script for bash, zsh, fish,
PowerShell or Elvish. Save it where your shell looks for completions:

```sh
subway completions bash > ~/.local/share/bash-completion/completions/subway
subway completions zsh > ~/.zfunc/_subway      # with ~/.zfunc in fpath before compinit
subway completions fish > ~/.config/fish/completions/subway.fish
subway completions powershell >> $PROFILE
subway completions elvish >> ~/.config/elvish/rc.elv
```

Every release archive includes the man page, `subway.1`, and Homebrew installs it.
From a clone of this repository, you can build it with
`cargo xtask man target/man` and read it with `man target/man/subway.1`.

## Exit codes

| Code | Meaning |
|---|---|
| 0 | Success, including stopping `--watch` with Ctrl-C |
| 1 | No station matched, the MTA couldn't be reached, `subway fav` couldn't read or write the config file, `subway fav rm --station` was given a station the favorite doesn't have or its last one, the default favorite isn't there or is hidden by a command or a stop ID, `subway follow` found no train to follow at the station, or the trip given with `--trip` isn't in the MTA's feeds or doesn't stop at the station given with it |
| 2 | A usage error, such as a line that doesn't exist, options without a station when there's no default favorite, a favorite's name that's empty, a command's name or a stop ID, starts with `-` or has a character that doesn't show as itself, `--walk` with a favorite of several stations, `--bell` without one direction at each station, `-d` in `subway alerts` without a station, a favorite or `-l`, `subway fav rm --station` with a station the favorite has more than once and no `-l` to pick one, `subway follow` at a station without `-l` or `-d` where it has several lines or trains both ways or with a favorite of several stations, a `--trip` that isn't a trip ID, or a station name that matches several stations; also `subway` alone without a default favorite, which prints the help |

## Data sources and attribution

`subway` uses the MTA's open data, listed on the
[MTA's developer pages](https://www.mta.info/developers) and subject to the MTA's
[terms and conditions](https://www.mta.info/developers/terms-and-conditions):

- **Train arrivals:** the MTA's eight GTFS-realtime subway feeds, all fetched on every
  refresh so that rerouted trains show up wherever they stop.
- **Service alerts:** the MTA's subway alerts feed.
- **Stations:** the MTA's
  [Subway Stations](https://data.ny.gov/Transportation/MTA-Subway-Stations/39hk-dx4f/about_data)
  dataset, bundled with `subway`: station names, lines, boroughs, routes and
  accessibility. The direction labels come from a table kept with `subway` instead,
  matched to the platform signs, since the dataset's labels are mostly generic
  ("Uptown", "Outbound").
- **Destinations:** the MTA's static GTFS subway schedule, from which `subway` bundles
  each trip pattern's destination and every stop's name. A train sent elsewhere, or on
  a pattern the schedule doesn't have, shows the last stop its live data lists.

Arrival times are the MTA's predictions and can be wrong or change. This project
isn't affiliated with or endorsed by the MTA.

## Contributing, security and license

- To report a bug or suggest a change, see [CONTRIBUTING.md](CONTRIBUTING.md).
- To report a security problem, see [SECURITY.md](SECURITY.md). Please don't open a
  public issue for it.
- Changes in each version are listed in [CHANGELOG.md](CHANGELOG.md).

`subway` is released under the [MIT license](LICENSE).
