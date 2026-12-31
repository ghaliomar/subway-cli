# Architecture

How `subway` is put together, and why. This is for people who want to work on the
code. For using the tool, see the [book](https://ghaliomar.com/subway-cli/), whose source is
in `docs/src`; for setting up, testing and sending changes, see [CONTRIBUTING.md](CONTRIBUTING.md).

The module docs (`cargo doc --open`) go into more detail; this page is the map.

## What it does

`subway` shows the next trains at a New York City Subway station, in each direction,
with the service alerts that affect them. It reads the MTA's public realtime feeds,
which need no API key, and draws a board in the terminal:

```text
14 St-Union Sq                                                  updated 11:23:55
↑ Uptown & Queens · 8 Av · Uptown & The Bronx
   4   Woodlawn                 now   7  15  25
   L   8 Av                       2   6  10  18  23

↓ Downtown & Brooklyn · Brooklyn
   L   Canarsie-Rockaway Pkwy   now   4   9  13  18  22  27
```

It also shows where one train is along its trip (`subway follow`), searches stations
(`subway search`), lists alerts in full (`subway alerts`) and keeps favorites in a
config file (`subway fav`).

## Principles

- **Pure core, input and output at the edges.** Parsing feeds, finding stations,
  choosing which trains and alerts to show, and laying out the board are plain
  functions. They take data in (feed bytes, alert JSON, the current time, the
  terminal's width) and return values. Only `feeds`, `alerts::fetch`, `config`,
  `term` and the commands touch the network, files, the clock or the terminal. So the
  tests run offline and give the same result every time, without any mocking.
- **A library and a thin binary.** `src/lib.rs` holds everything; `src/main.rs`
  parses the arguments, runs a command and turns the result into an exit code. The
  library exists for the binary and its tests. It's documented as internal, and may
  change in any release: the command line is the public interface, not the Rust API.
  So is the JSON that `--json` prints, which has types of its own in `json`, built
  from the core's, rather than `Serialize` on the core's types: the library can change
  without changing the format.
- **No async runtime.** A board needs nine HTTP requests (eight trip feeds and the
  alerts) at once. That fits in `std::thread::scope`, with one blocking HTTP client.
- **No build-time tools.** `cargo install subway-cli` must work with nothing installed
  but Rust and a C compiler: no `protoc`, no code generators. Generated code and
  derived data are committed to the repository.
- **Every item is documented**, private ones included, and the lints enforce it.
  Comments explain why, not what.

## Module map

```text
src/
├── main.rs           the binary: parse arguments, run a command, exit code
├── lib.rs            crate docs and the module list
├── cli.rs            clap definitions; makes `show` the default command
├── commands/         one module per command (show, alerts, follow, search, fav,
│                     completions), plus where output goes, errors and exit
│                     codes, watch mode, and the test hooks
├── stations.rs       the bundled station list: complexes, normalization, search, resolve
├── fuzzy.rs          the Indel similarity ratio used by search
├── direction.rs      railroad directions, and parsing direction words (`up`, `s`, …)
├── feeds.rs          fetching the eight realtime trip feeds over HTTPS; error reasons
├── gtfs_rt.rs        the GTFS-realtime protobuf messages, declared by hand
├── arrivals.rs       upcoming trains at a station, one trip's stops and where its train
│                     is, route and line names, trains that may not come, stale data
├── bell.rs           which trains watch mode rings the terminal bell for, once each
├── trips.rs          following one trip from one refresh to the next: the stops it has
│                     left; renamed, missing, ended, continued or lost
├── headsigns.rs      where a train is going, from bundled static schedule tables
├── alerts.rs         service alerts: parsing, classification, relevance, what's coming
│                     up, refresh cache
├── time.rs           New York time for everything shown
├── config.rs         the config file: where it is, reading and writing favorites and
│                     settings
├── json.rs           `--json` output: its own types, built from the core's
├── term.rs           color decisions, terminal width, watch mode's in-place redraw
│                     and bell
└── render/
    ├── styled.rs     styled text measured in terminal columns, with atomic spans
    ├── badge.rs      route badges in official colors
    ├── wrap.rs       wrapping that never splits a badge; hanging indents
    ├── color.rs      color modes and the 256-color fallback
    ├── board.rs      the departure board
    ├── trip.rs       one train, for `subway follow`: the headline and the warnings
    ├── track.rs      its track, with the stops and the train on it
    └── alerts.rs     alert lines under a board or a train, and the full alert lists
data/                 stations.csv, direction-labels.tsv, headsigns.tsv, stops.tsv, compiled
                      into the binary
tests/                integration and command-line tests, fixtures, insta snapshots
xtask/                maintenance commands (`cargo xtask …`), never published
```

## How data flows

For `subway union sq`:

```text
argv ──► cli ──► commands::target ──► stations::resolve (or a favorite from config)
                                           │
              ┌────────────────────────────┴───────────────┐
              ▼                                            ▼
   feeds::fetch_all (8 feeds, in parallel)       alerts::fetch (at the same time)
              │                                            │
              ▼                                            ▼
   gtfs_rt messages ──► arrivals::upcoming       alerts::parse ──► alerts::relevant
              │         (+ headsigns)                          │
              └───────────────────┬────────────────────────────┘
                                  ▼
                        render::Board::draw(width)
                                  │
                                  ▼
                   lines of styled Text ──► term (color mode) ──► stdout
```

1. **Arguments.** `cli` parses the command line. A first argument that isn't a
   subcommand or a top-level flag means `show`, so `subway union sq` is
   `subway show union sq`. No arguments at all mean `show` too if the config file
   names a default favorite (`commands::target::names_default`, which `cli::parse`
   asks only then), and otherwise the help; `show` without a station shows the
   default (`commands::target::UserConfig::default_favorite`).
2. **What to show.** `commands::target` reads the config file, then looks the words
   up as a favorite's name, then as a station with `stations::resolve`; but a stop ID
   always means its station, before any favorite
   (`commands::target::station_by_stop_id`). The lines given with `-l` choose among the
   stations a name could mean (`stations::resolve_preferring`): those they stop at, if
   there are any. For the name saved with a favorite, its own lines do, whatever `-l`
   says. Several
   equally good matches are an error that lists them, rather than a guess.
3. **Fetching.** `commands::source` fetches the eight trip feeds (`feeds`) and the
   alerts (`alerts::fetch`) at the same time. Each source can fail on its own; the
   board shows what loaded and says what didn't.
4. **The core.** `arrivals::upcoming` finds each train's next stop at the station's
   platforms and its time; `headsigns` says where it's going. When a direction has
   none in the window, `arrivals::first_after` finds the next one, for "next in 52
   min". `alerts::relevant` sorts the alerts into those at the station, along its lines
   and elsewhere on them.
5. **Layout.** `render::Board` turns all of that, plus the current time and the
   terminal's width, into lines of styled text. Nothing in `render` knows whether it's
   writing to a terminal. A favorite of several stations gets a board for each, from
   the same fetch, stacked by `render::draw_boards`; only the last has the warnings
   and alerts (`Board::footer`), the alerts of every station, each once
   (`alerts::Relevant::merge`).
6. **Output.** `term` decides, separately for stdout and stderr, whether to use color
   and how many colors, and how wide the output is. The command writes the lines.
   With `--json`, the command builds `json::Board` from the same `render::Board`
   instead, so the JSON has what the board shows, ⚠ flags and warnings included, and
   prints it on one line. It lists every alert in full, details included, rather
   than the board's first four cut to two lines.

`subway follow` takes the same steps for one train. It picks the train at a station,
or a favorite of one station found as for a board (`commands::target::find_target`),
on one line in one direction, among those
`arrivals::upcoming` finds that have yet to leave the station, or takes the trip ID
given; `arrivals::trip_stops` then finds that trip in the feeds, with the stops still
ahead of it and where the MTA reports the train (`arrivals::Trip::position`), and
`trips::Followed` holds it with the stops it has left. `alerts::relevant_to_train` picks its alerts, fetched beside the feeds as for a
board, and `render::TripView` draws it all, or `json::Follow` gives it as JSON. Every
feed is fetched, but the text warns only about the one the train is in.

Watch mode (`--watch`) repeats steps 3 to 6 every `--interval` seconds, redrawing the
board in place (`term::Screen`). Alerts change slowly, so `alerts::AlertCache` fetches
them at most every 2½ minutes and keeps the last good copy when a fetch fails, for
`subway follow` too. With
`--bell`, `bell::should_ring` decides from each refresh's trains, a pure function of
them, the time and the trains that have rung, whether a train has come within reach;
the frame then rings the bell (`term::Screen::ring`), on a terminal only, and
`bell::status` says where it stands, for a line in the board's footer
(`render::Board::bell`).

## The domain, for newcomers

You don't need to know the subway to work on this code, but a few of its quirks shape
the design.

### Platforms and complexes

The MTA lists its stations one row per **platform**: a GTFS stop ID such as `635` or
`L08`, the routes that normally stop there, and the text on the platform's signs for
each direction. Realtime arrivals are reported per platform, by stop ID.

Riders don't think in platforms. 14 St-Union Sq is one place, but three platforms on
three lines: `635` (4 5 6), `L03` (L) and `R20` (N Q R W). Platforms that share an MTA
*Complex ID*, which riders can walk between, form a **complex**
(`stations::Complex`). "Station" in anything a user reads means a complex. A board
covers every platform of the complex; a stop ID typed by the user names its whole
complex.

Station names are ambiguous and abbreviated. There are six stations called 86 St, and
people type "86th street lex" for "86 St" on the Lexington Av line. So search
normalizes words ("street" → "st", "14th" → "14"), scores each station by how well
the query's words match its name and its context (line names, routes, borough), and
forgives typos with a fuzzy ratio. If several stations score within a point of the
best, the user is asked to choose.

Accessibility is per platform too, and per railroad direction: the MTA's data says
whether each platform is accessible both ways, one way or not at all. So a complex
can be accessible on some lines and not others, and `subway search` lists each line's
when they differ. The data says how a station was built, not whether its elevators
work today, which `subway` can't see, so search always says so.

### Railroad direction versus compass direction

Every track has a **railroad direction**, north or south: the `N` or `S` at the end of
a realtime stop ID such as `635N`. It's a convention, not a compass bearing. In
Manhattan, north is uptown; in Brooklyn it usually means towards Manhattan, even where
the line runs east and west.

So the board never says "Northbound" if it can help it. Each direction's section is
headed with an arrow, ↑ for railroad north and ↓ for south, and the text on the
platform signs for that direction: "Manhattan" and "Canarsie - Rockaway Parkway" at
Bedford Av. The labels follow the arrows, so the heading always agrees with where the
trains under it go. At a terminal, the onward direction has no sign and no trains, and
is left out. `-d up` and `-d down` mean railroad north and south everywhere, since
that's how riders use the words.

The sign text comes from a hand-maintained table, `data/direction-labels.tsv`, rather
than from the MTA's station data, whose labels are mostly generic ("Uptown",
"Outbound"). The rest of `data/stations.csv` comes from the MTA's Subway Stations
dataset on data.ny.gov; `cargo xtask refresh-data` merges the two.

### Why all eight feeds are fetched

The MTA splits realtime data into eight feeds by route group (`1 2 3 4 5 6 7 S`,
`A C E`, `B D F M`, `G`, `J Z`, `N Q R W`, `L` and the Staten Island Railway). Every
board fetches all eight, even for a station served by one route. Reroutes, common at
night and on weekends, send trains through stations their routes don't normally
serve, and those trains are in their own route's feed. The eight requests run in
parallel and take a fraction of a second together.

### Where a train is going

Realtime trip updates don't say where a train is headed. Their trip IDs carry a
*shape*, the route, direction and stopping pattern (`1..S03R` in `000600_1..S03R`),
and the MTA's static schedule gives each shape a headsign ("South Ferry"). `subway`
bundles two tables built from the static schedule: shape → headsign
(`data/headsigns.tsv`) and stop → name (`data/stops.tsv`). The tables are regenerated
with `cargo xtask refresh-data` (see CONTRIBUTING.md), not downloaded at run time.

The ID isn't always right. When the MTA sends a train to another last stop, its trip
keeps its ID and lists the stops it makes now: an A whose ID says Far Rockaway ran to
Lefferts Blvd for its whole trip. So the board and `follow` show the name of the last
stop listed (`headsigns::headsign`), and the ID's headsign only if that isn't known.
Where the two differ, `arrivals::Trip::rerouted_from` has the ID's. Every headsign is a
stop's name but one: the headsign Jamaica Center-Parsons/Archer is the stop Jamaica
Center-York College. They're one place, and the stop is always shown by the headsign, as
in the station list. A trip on a shape the schedule doesn't know, often one added in
real time, has only its last stop to go by. And one with no train yet that lists one or
two stops doesn't say where it goes: D trips at their first stop have had their list cut
to two for 13 minutes.

The last stop is the last one the trip lists (`arrivals::last_stop`), and a board leaves
out the trains that end at its station. The L at night is the exception: its feed lists 8
Av, where its trains to Manhattan end, without a time and first, or now and then in the
middle, so 6 Av comes last. A stop without a time counts as the last if it's the end of
the line that way, which its platform shows by having no sign for that direction
(`stations::is_line_end`). In the recordings, only 8 Av was, and the few others listed
without a time were for a refresh or two.

### Trains that never leave their first stop

The 1 to 7 feed carries scheduled trips that no train runs, mostly trips the MTA never
assigned a train to. They sit at their first stop with frozen predictions for an hour
or more, while their times at the stations down the line count down to `now` and pass.
A trip lists only the stops still ahead of it, and its first stop only with a
departure until it leaves, so one snapshot is enough to tell that a trip hasn't left
(`arrivals::likely_ghost`): its first stop has a departure and no arrival. Whether a
train is assigned is the MTA's `is_assigned`, in its extension of the trip descriptor.
A trip that hasn't left 5 minutes after its departure time, with no train assigned, or
10 minutes after in any case, is marked `?` on the board and `likely_ghost` in the
JSON. Lateness counts by the feed's own clock, its header's time if that's earlier than
now (`arrivals::feed_clock`): a feed's trips are as of that time, so a feed the MTA
has stopped updating, or the last one watch mode keeps showing while the feeds can't
be reached, would otherwise make every trip at its first stop look later and later.
The thresholds come from a 24-hour recording of the feeds, in which hardly any real
train left that late (`likely_ghost`'s docs give the numbers). Since a few did, the
board marks these trains rather than hiding them. The L and A C E feeds drop the trips
no train runs, so the rule hardly ever applies there. The rule runs on all eight feeds,
but was measured only on the three recorded, the 1 to 7, L and A C E; of the others,
the saved N Q R W fixture lists no trip's first stop with only a departure, so the rule
doesn't apply to it.

### Following one train

A trip ID, such as `063100_6..S01R`, names one train's trip: its scheduled start, in
hundredths of a minute after midnight, then its shape. `subway follow --trip` takes
one as `subway <station> --trips` shows it, and looks in every feed for it, since the
route in the ID doesn't say reliably which feed has it: the Rockaway Park shuttle's
trips (`H`) are in the A C E feed, and a train can be in a feed that isn't its
route's, as a D was in the A C E feed of the snapshot in `tests/fixtures/ghosts/`. With a station, as `subway follow 635
--trip …`, that station is the rider's, as if the train had been picked there, and the next
train there is on the trip's own line and direction.

The 1 to 7 feed can list a trip twice: the train running it, and its schedule's copy,
which no train runs, frozen at its first stop with stale predictions, as above.
`arrivals::trip_stops` follows the copy that has left its first stop, or of two alike,
the one predicted later at its last stop, which the stale copy never is; picking a
train at a station counts such a trip once.

When there's no train to pick, the message says what the data lists, not what's due, as
a trip can be listed later that's due in the same hours. If every trip listed at the
station on that line, going that way, ends there, the line ends there and there's none to
catch (`commands::follow::line_end`). The trips tell it, since the platform signs can't
always: the 6 ends at Brooklyn Bridge, where the 4 goes on under the same signs, and
lines end short at night. Without a trip listed there, the signs do, by having no word
for that way; in the recordings, no train left a station a way it had none for.

Where the train is comes from its vehicle position in the feed, not from its predicted
times, which run ahead of a train that's held. `arrivals::place` reads it against the
stops the trip lists, since the lines report it differently: the 1 to 7 and the L say a
train is at the next stop or on its way there, while the other lines say one between
two stops is still at the one it left, though the trip no longer lists that one. The
result (`arrivals::Position`) is that it's at the first stop listed, on its way there,
or hasn't started; or nothing, if the feed gives no position or one that fits none of
these, and the view then says that it isn't known rather than guess. The lettered lines
say for a moment that a train is stopped at its first stop before it leaves, but a train
that has made no stop yet has no stop sequence, which tells the two apart.

Not every position is a train's. The lettered lines but the L give one for a trip that
no train is assigned to as well, "stopped" at each stop from the time it's due there,
and once a train is assigned, the trip often goes back to its first stop. So a trip
without a train (`arrivals::Trip::assigned`) either hasn't started or is nowhere known,
and it has left no stops. Its list loses them all the same, as its schedule goes on, so
in watch mode, `Followed::next` keeps those that go, with the times they had: else the
rider's stop would be gone just before a late train comes to it. Once a train is
assigned, the feed's list is taken as it is.

The feeds list only the stops ahead of a train, so `trips` works out those it has left
(`trips::Followed::passed`). In watch mode, a stop gone from the top of the trip's list
since the last refresh has been left, by about that refresh's time (`Followed::next`).
Not so a stop listed after the one the vehicle position says the train has just left:
that one goes because the train will skip it. Unless every stop that went was due, or
they went together, each due in the next minute and within 10 seconds of the stop after
it, with the rest of the list as it was: then the train made them, and its position is
stuck, as it is on some D trains for a whole trip. Stops that go otherwise are kept
(`Followed::dropped`); once the rider's has been one of them for 2 minutes, the train is
said not to stop there. And the time is given only if the train was watched: not if it
was last seen more than 90 seconds before, as when a laptop sleeps, nor if more than two
stops went at once, which no train makes in that time. The list starts over once a train
is assigned to a trip that had none.

On first sight there's nothing to compare with, so `Followed::found` infers them from
the trains behind: those on the same route, in the same direction, whose lists end with
all of this trip's. The stops the nearest of them still has before that are the ones
this train has left, as far as every such train agrees and the vehicle position allows.
In the recording, checked at every refresh of every trip seen from its start, one or
more were wrong 0.2% of the time on the 1 to 7, 0.1% on the L and 0.7% on the A C E. Any
that aren't confirmed are left out, as showing no stop is better than showing a wrong
one.

The Staten Island Railway's feed often gives a running trip's last stop as a whole run
after its own clock, sliding, until the trip leaves the feed, a few minutes after its
next-to-last stop or up to 53: 42 minutes for a local, and 25, 31 or 36 for the rush
hour's patterns. As the time is worked out and the trip can stay after it, a train there
isn't said to be `late reaching` its last stop. In the recording, it did for every trip
at night, and in the morning for nearly all to St George. Trips that haven't started
have it right, so the time those take from the stop before stands in for it, whenever
the feed's leaves over a minute more for that leg (`arrivals::gives_last_time`). Without
that, a trip would never seem near its end, and would be lost instead of ended. Real
times stand. Boards don't need it: they leave out trains that end at the station.

`render/trip.rs` writes the view's words: the headline, which says when the train is at
the rider's stop and where it is now, and the warnings. It also decides which predicted
times to believe. When what a train does next is overdue, leaving its first stop or
reaching the next one, the feed often leaves the times further on as they are, and
they'd run down while the train stands still. So those count from now, as much later as
the train is overdue (`arrivals::Trip::due`), and `commands::follow` picks the next
train by the same times, so that a trip that never left isn't picked before a real one.
In the 24-hour recording, trains 3 minutes late or more came 6 to 7 minutes after the
feed's time, by the median, and a minute and a half after this one. It's still the least
it can be, so from a minute late on it's shown with a `+`. A trip without a train is
shifted only while it's at its first stop, as nobody knows where a train for it would be
after that, and the JSON isn't, as it has the feed's times. After that, minutes that go
down along the track can't all be right, and those that contradict the rider's own
stop's are left out. `render/track.rs` decides which stops have rows and draws them.
It's apart so that one rule can hold for a whole trip: the rows hold still from one
refresh to the next, from four stops before the rider's until the train has left the
third after it, and the train moves down them. For the same reason, the headline takes
one line only where the longest one the trip is likely to get fits, and two otherwise,
and the warnings about the data and the alerts come under the track, where one that
comes or goes doesn't move it. There's always one blank line above the track. If the
trip is known to have started before the first stop shown
(`trips::Followed::started_earlier`), a row above that stop says so, a `│` or the count
of the stops left out, which also keeps the rows still as the train leaves it.

With `--watch`, `subway follow` keeps following the trip by its ID, which the 24-hour
recording found steady enough: a train picked from a board kept its ID until it reached
the station 92 to 99% of the time, depending on the line. When the ID is missing from
the trip's feed, it's looked for in the other feeds, as a train can move to another
route's feed; failing that, `trips::Followed::next` decides what became of it from the
state before and the new snapshot of its feed, a pure function: a new trip with the same
base ID (`arrivals::base_trip_id`, up to the direction letter) is the same trip renamed,
the change the recording saw in 76 of 80 mid-trip changes on the 1 to 7; a trip last
seen with at most two stops to go, whose last stop was due then or within 2 minutes
after, or comes due while it's missing, has ended; a new trip on the same route, express
or not alike, and direction, due at one of its stops within 2 minutes of it, continues
it; otherwise it's missing for up to 5 minutes, as trips come back under the same ID
after a median of 2½ minutes, and then lost. A trip lost with more stops to go hasn't
ended, whatever its times: one lost halfway would seem to have arrived once its last
stop is due, and a train that's stuck can have all its times past. With one or two, it's
safe to wait for the last stop to come due: the L drops over half its trips when they're
two stops from the end, and of the 240 the 24-hour recording ends this way, none came
back short of its last stop. An ID that's still there can also be only the schedule's
copy, once the train has been renamed or is gone: if the trip had a train on its way,
and what has its ID is at its first stop without one, the trip counts as gone from the
feed. "New" means it wasn't in the last snapshot that had the followed trip
(`trips::Followed::neighbors`): a trip beside it then is another train, such as its
schedule's copy with the same base ID, or an express just ahead of a local, and 92 of
the recording's 97 ID changes didn't overlap. The one exception is the usual rename: a
trip whose ID is the bare base takes over from one whose ID had more, even if they
overlapped. The MTA's own train ID, in its extension of the trip descriptor, isn't a
better key: its exact text changes along the trip, and its normalized form is shared by
a train and its schedule's copy, and used again the next day.

The trip's own warnings come from the same facts as the board's `?`: a trip that's a
likely ghost (`arrivals::likely_ghost`, by the feed's clock), or else one no train is
assigned to (`arrivals::Trip::assigned`), gets one line saying it may not come. All
feeds but the L's say only that a trip has a train, never that it has none, so a trip
that doesn't say has none, if any trip in its feed has the MTA's extension. A feed
without it says nothing either way, rather than a warning about every trip.

With a station, the view also says when the next train on the line, going the same way,
is due there (`commands::follow::next_train`). It's taken from the same list of trains as
the one picked (`trains_at`), by the same times and rules, so the two never disagree about
which comes first: the first after the train followed, while that's still coming, or else
the first due from now, as the train followed has left, may not come, isn't in the feed or
won't stop there. Never the train followed under any of the IDs it has had, nor under the
bare base of one of them, nor, while it has the bare base, a trip with a suffix on it: as
`trips::Followed::next` takes renames. A trip on the same base with another shape is
another train: `038250_F..N21R` and `038250_F..N54R` ran 8 minutes apart. Its minutes count
how late it is up to now, as the view does once it's followed (`render::late_known_until`),
though the trains are put in order by the feed's clock, as for the train picked. It's worked
out again at each refresh, from the feeds just
loaded, and when the line's feed doesn't load, nothing is said rather than something old.
`follow` never switches to it: once the train followed has left the station, won't stop
there, or may not come, the view prints the command that follows it, with the stop ID of the
platform it's due at as the station: `subway follow 128 --trip 027200_1..N03R`. Only for a
trip ID of letters, digits, `_` and `.`, which every shell takes as it is, cmd.exe included,
as it comes from a feed: there's no quoting that's right for all of them. Stop IDs are
letters and digits, and always mean their station.

### How alerts are grouped

Service alerts come from a separate feed, in JSON: the MTA's extensions, which carry
each alert's type ("Delays", "Planned - Stops Skipped") and a human-readable "when",
aren't in the standard protobuf definitions. Each alert applies to one or more scopes:
a route, a stop, a direction, or a combination.

- **Kinds.** An alert is *urgent* (something is wrong now: delays, suspensions), or
  planned work and information. Some kinds (station notices, boarding changes, extra
  service) don't change which trains a rider can catch.
- **Timing.** An alert shows while one of its periods is under way, and a little
  before one starts if the MTA gives a lead time.
- **Groups.** For a station and its lines, each alert goes to the first group it fits:
  **here** (it names one of the station's stops), **line** (it covers a whole route),
  or **elsewhere** (it names other stops on those routes). Within a group, urgent
  alerts come first.
- **⚠ on a heading.** When an alert here changes service and is under way, the
  affected direction's heading gets a yellow ⚠, so a rider sees at a glance that their
  train is affected.

`subway follow` groups them for its train instead (`alerts::relevant_to_train`): the
stops ahead of it stand in for the station's, and a service change under way at a stop
the train skips is *here* too. The trip feeds leave skipped stops out of a train's
list, so an alert such as "Coney Island-bound F skips 4 Av-9 St" names only stops the
train doesn't make, and by the station's rule it would only be counted. If the stops it
names are behind the train, it is: a stop the train has left is known if watch mode saw
it left or a train behind confirms it, and one it skipped, or made earlier, is told by
the order of the stop IDs along the line (`F18`, `F20`, `F21`, …). An alert can also name
stops on a line that the train's stops tell nothing of, as the one for the F's closure
around York St does for an F in Queens. Those don't count if any other is behind the
train and none is known not to be; if nothing is known of any, the alert is shown, as it
may be ahead. Each platform is compared once, however often a trip lists it, since a
broken or hostile feed can list one thousands of times.

The board shows up to four alerts from *here* and *line*, two lines each, and says how
many more there are; `subway alerts` shows everything in full. Its `--json` builds
`json::AlertList` from the same groups, so the JSON lists the same alerts in the same
order, each with its group.

`subway alerts --upcoming` looks ahead instead: `alerts::upcoming` keeps the alerts
with a period starting within the next days that aren't under way now, each at its
next start, and in order of it. For a station or lines, it keeps those `relevant`
would put in any group, through the same scope matching, but doesn't group them, so
`render::upcoming_list` lists them under the New York day they start on.

### Feed text is untrusted

Alert text and route IDs come from the network and end up on the user's terminal. If
the MTA's endpoint, or a CDN in front of it, were compromised, they could carry escape
sequences that retitle the terminal, write to the clipboard or clear the screen. So:

- `alerts::parse` removes every control character and bidi control from the alerts'
  text, and cuts it to about ten times the longest real alert (`alerts::MAX_*`). It
  also removes the invisible characters, the bidi marks, zero-width characters,
  invisible math operators and Mongolian vowel separator (`alerts::is_invisible`):
  they can't act on the terminal, but they let two alerts that look the same differ,
  and can confuse a screen reader. Tag characters and the soft hyphen are left out,
  since they spell flags or can show. Each set has one definition,
  `alerts::is_bidi_control` and `alerts::is_invisible`, which the rendering, the JSON
  and `cargo xtask refresh-data` share; the last refuses station data with any of
  them, or with a line break (`alerts::is_line_break`).
- Route IDs from either feed must be 1 to 4 ASCII letters and digits
  (`arrivals::feed_route`); a train with any other route is shown as `?`, and an
  alert scope that names one is dropped. Trip IDs, which the board shows only with
  `--trips`, must be 1 to 64 printable ASCII characters (`arrivals::feed_trip_id`), or
  the train has none; one is never cut short, since a shortened ID names no trip.
- As a second line of defense, `render::Span` drops control characters, bidi controls
  and invisible characters from any text it's given, but for the zero-width
  non-joiner and joiner: the feeds' text has lost them already, and text someone
  typed, such as a favorite's name, needs them to join emoji and shape Persian and
  Indic words. Style codes are added only when a line is rendered, so this costs
  nothing legitimate.
- JSON output gets feed text after the same checks as the board, and
  `json::write_line` also escapes every control character, bidi control and invisible
  character left in its strings, not only the ASCII ones JSON requires. So JSON
  printed on a terminal is as harmless as the board.
- Usage errors are rendered by `clap`, not `Span`, and repeat arguments as typed,
  which a script may have taken from anywhere. `commands::error::report_usage`
  passes them through `render::terminal_safe`, which keeps only their styles (SGR
  codes) and line breaks.
- Nothing is quadratic in the size of the input: de-duplication uses hash sets, and
  measuring how much of a text fits doesn't measure it again for each character.

`tests/hostile_feeds.rs` checks the output of the commands on feeds built to attack
the terminal, and their usage errors on arguments built to attack it.

### Time

The subway runs on New York time, so every clock time shown is New York's, whatever
the computer's time zone. The time zone database is compiled in (through `jiff`), so
this works on Windows and in minimal containers. Arithmetic uses absolute instants,
so daylight-saving changes can't skew the minutes until a train.

## Key decisions

### TLS: rustls, aws-lc-rs and the platform verifier

The HTTP client is `ureq` with rustls, not OpenSSL, so static Linux binaries (musl)
build and run without system libraries.

- **Crypto provider: aws-lc-rs**, rustls's default. An earlier draft used `ring`, but
  rustls deprecated its `ring` provider (it lacks post-quantum key exchange), and a
  deprecated provider could later disappear from the binary users install. aws-lc-rs
  costs about 1.5 MB of binary size and a slower clean build, and needs a **C
  compiler**, but nothing else: no CMake, no NASM (rustls enables prebuilt assembly),
  no clang or bindgen (bindings are pregenerated for the release targets). On Windows
  the C compiler is MSVC Build Tools.
- **Certificates: the operating system's verifier** (`rustls-platform-verifier`), not
  a bundled root list. Certificates are checked by Security.framework on macOS, the
  Windows certificate store, and the system CA bundle on Linux. User-installed and
  corporate roots work, and there's no root list to keep current.
- **Missing CA certificates.** A minimal Linux container without the CA certificates
  package fails every connection. After a TLS failure, `feeds` checks whether the
  system's trust store is empty, using the same loader as the verifier
  (`rustls-native-certs`), and if so says to install the package instead of a generic
  "secure connection failed".

### Protobuf: hand-declared messages

The realtime feeds are GTFS-realtime protocol buffers. The `gtfs-realtime` crate
generates its code in a build script, which needs `protoc` installed, and that would
break `cargo install`. Generating code in an xtask would work, but adds a generator to
maintain and about a thousand undocumented lines for fields nobody reads.

The board needs a handful of fields: the trip ID, the route ID, the stop time updates
and the feed header's timestamp, and of the MTA's extensions, only `is_assigned`, for
[trains that never leave their first stop](#trains-that-never-leave-their-first-stop).
`subway follow` also reads the vehicle positions, entities of their own that say
whether a train is stopped at a stop or moving to it, for
[where its train is](#following-one-train).
`gtfs_rt.rs` declares just those messages with `#[derive(prost::Message)]`, which is
what the generator would emit for them, with field numbers from the official
`gtfs-realtime.proto`. The decoder skips fields a message doesn't declare, so
everything else in the feed is ignored. If more fields are needed, add them the same
way.

The MTA's extensions are proto2 extensions: its `nyct-subway.proto` extends the trip
descriptor with a `NyctTripDescriptor` at field 1001. On the wire, an extension is an
ordinary field with its number, so `gtfs_rt::TripDescriptor` declares it as one,
`nyct`, without any extension support from `prost`. It's declared as bytes and decoded
only when `TripDescriptor::is_assigned` reads it, so an extension that doesn't decode,
garbage or an `is_assigned` of the wrong type, counts as no extension rather than
failing the whole feed, which would take every 1 to 7 train off the board. An entity's
vehicle position (`gtfs_rt::FeedEntity::vehicle`) is kept as bytes too, for the same
reason, and so that a board spends no time on it: `vehicle_position` decodes it, only
when a trip is followed. Of the extension's message, only `is_assigned` is declared,
not the train's ID, a string nothing reads.
One case can't be tolerated without a hand-written decoder: a field 1001 that isn't
length-delimited at all, such as a varint, fails the feed as bad data, as any declared
field with the wrong wire type does in `prost`, where it was skipped before. Tests in
`gtfs_rt.rs` pin both behaviors. Every snapshot of the 24-hour recording of the 1 to
7, L and A C E feeds carries it as declared.

### Fuzzy matching: a hand-rolled Indel ratio

Search forgives typos with the *Indel* similarity ratio: `100 × (1 − distance /
(len(a) + len(b)))`, where the distance counts single-character insertions and
deletions (no substitutions, unlike Levenshtein). It's the formula of the rapidfuzz
library's `fuzz.ratio`.

The `rapidfuzz` Rust crate has the right formula, but its latest release dates from
2023, and in that release its batch comparator returns a different ratio than its
single-pair one. Station words are short, so a plain longest-common-subsequence table
is fast enough: `fuzzy::ratio` is about twenty lines with no dependency.

The query is compared with every station, so `stations` checks its length before
normalizing it. Over 200 characters (`stations::MAX_QUERY`), the command line gives
a usage error and the config reader skips the station with a note.

Search scores are pinned down to the last bit, because results within one point of
the best count as ties, so a last-bit difference could change which station a query
finds. The ratio does its arithmetic in rapidfuzz's order, and word scores are summed
with Neumaier's compensated summation (`stations::neumaier_sum`); changing either may
change what a borderline query finds. `tests/stations_golden.rs` checks about 1,200
queries, comparing scores bit for bit.

### The config file on macOS

On macOS and Linux the config file is `$XDG_CONFIG_HOME/subway/config.toml`, or
`~/.config/subway/config.toml`. On macOS that's deliberate: the `dirs` crate and many
tools use `~/Library/Application Support`, but `subway` has used `~/.config` since
0.1.0, and its users' files must keep working. On Windows the file is
`%APPDATA%\subway\config.toml`.

The path rules are pure functions of the environment's values, compiled and tested on
every platform. Tests don't change the real environment: `std::env::set_var` is
`unsafe` in Rust 2024, and unsafe code is forbidden in this crate.

The file is TOML, read leniently, because people edit it by hand: a favorite without a
station is skipped, a line that doesn't exist, or a `walk` out of range, is left out,
and a direction it can't read means both, each with a warning when the favorite is used
and in `subway fav list` (`config::Config::favorite_problems` says what for), a key in
`[settings]` that isn't a setting, or a setting with a bad value, is left out with a
note when a board is shown, and only a file that isn't TOML at all is an error, which
says where the problem is. Only `subway fav` stops at that error (or at a file it can't
read), since it would otherwise overwrite the file. Looking up a station in `show` and
`alerts` turns it into a note on stderr and goes on without favorites, or settings for
`show` (`commands::target::read_config`), so a broken file never keeps anyone from a
board.

A favorite is a list of stations (`config::Favorite::stations`), each with its own
lines, direction and walking time (`config::Stop`), since the walking time is to one
station's platform. A favorite of one station is written in its own table, as
favorites were before they could have several; one of several lists them in a
`stations` array of tables. The list wins over a station in the favorite's own table,
an entry of it without a station is left out, and a favorite whose list has no station,
or whose own `station` isn't text, is skipped (`config::Config::stationless`), each with
a warning; `commands::target::favorite_notes` and `stationless_note` word them.

The settings (`config::Settings`) are the defaults of `show`'s options, which is why
`ShowArgs` keeps `--window` and `--interval` as `Option`s: the command line comes
first, then the favorite for what it saves (lines, direction and walking time, which
no setting covers), then the setting, then the built-in default (`ShowArgs::window_minutes` and
the methods beside it). Only `show` reads them, and only `show` notes their problems
(`commands::target::UserConfig::settings`). The default favorite is a setting too,
`default`, the default of `show`'s station; `subway fav default` changes it through
`config::Config::set_default` and `clear_default`, which keep the rest of
`[settings]` as it was, and the file is saved as for `fav add`.

A favorite named after a command can't be reached, since `subway <name>` runs the
command. `subway fav add` refuses those names (`config::RESERVED_NAMES`, which a test
keeps equal to the commands), but a file edited by hand, or written before a command
was added, can still have one, so reading favorites notes each such favorite
(`commands::target::hidden_favorite_notes`), with the command names taken from the
`clap` definitions, so a new command is covered as soon as it's added. The same goes
for a favorite named like a stop ID: a typed stop ID always means its station, since
it's the one name for a station that can't be mistaken for another, and suggested
commands name stations by it, so such a favorite is hidden too, and noted.

Writing always gives the same text for the same favorites (`config::config_to_toml`):
a two-line header comment, tables sorted by key, fields in a fixed order, and strings
with JSON's escapes, which keep the file ASCII, except that characters beyond U+FFFF
get TOML's 8-digit escape.
Everything else in the file is kept as it was read (`config::Config`): tables a later
release reads, keys in a favorite or one of its stations that the reader doesn't know
(after the fields), values of their fields that aren't what they would be written as,
such as a misspelled direction (in their place), fields a list of stations overrides,
entries of a list without a station (in their place), and entries of `[favorites]` it
doesn't read as favorites, such as one shaped for a later release or one whose name
another entry has in another case. A `favorites` that isn't a table is kept too, and
saving a favorite then fails; reading favorites notes it
(`config::Config::favorites_not_a_table`,
`commands::target::favorites_not_a_table_note`), since the file may well hold
favorites written the wrong way, such as `[[favorites]]`. So favorites
change only through `Config::add_favorite` and `remove_favorite`, which also drop the
entries of that name in other cases, so none comes back in its place. The rest is
written in the same layout: values outside any table first, then a header per table,
keys in sorted order, arrays and inline tables on one line. Every key and string goes
through the same escaping, so nothing in the file can turn into another key or table
when it's written back. Before replacing the file, `config::save_config` reads the new
text back and requires the same config, floats compared bit for bit: the parser limits
nesting, and this layout can nest deeper than a file written by hand. It also refuses a
file more than 16 times as long as the old one plus 64 KiB, since each header repeats
its table's whole path. Either way the file is left as it was, with an error. Comments
aren't kept: the `toml` crate doesn't keep them, and `toml_edit`, which does, would be
another dependency for little gain.
`tests/fixtures/config/` holds files `subway` must keep reading, and writing exactly as
they are but for the header comment, which says more since there are settings, and
for `emoji.toml`: its JSON surrogate-pair escapes aren't valid TOML, so it must be
reported as malformed.

### Colors: the 256-color fallback and the badge table

Route badges and other colors are 24-bit. A terminal that says it shows 24-bit color
(`COLORTERM=truecolor` or `24bit`), or a Windows console that understands ANSI codes,
gets them as they are. Anything else gets the 256-color palette, because some
terminals, older versions of macOS Terminal.app among them, show 24-bit colors
wrongly.

- **Text colors** map to the nearest palette color as the Rich library chooses it,
  step for step (`render::color`): greys to black, white or the grey ramp, other colors
  to the 6×6×6 color cube.
- **Badge backgrounds** use a fixed table instead (`render::badge`). Rich's mapping
  turns the 1 2 3's red and the B D F M's orange into the same palette color, so those
  badges couldn't be told apart. The table holds, for each distinct official line
  color, a palette color chosen by perceptual distance (CIEDE2000), skipping the first
  16 colors, which terminals theme. Every distinct official color gets a distinct
  palette color.

Whether to use color at all is decided per stream: only on a terminal, and never when
`NO_COLOR` is set to a non-empty value. So `subway union sq | less` prints a plain
board, while errors on stderr can still be in color.

### Test hooks

The command-line tests run the real binary, which would need the network and give
different trains every time. A Cargo feature, `test-hooks`, adds two environment
variables (`commands::source`):

- `SUBWAY_FIXTURES=<dir>` reads the trip feeds and alerts from saved files instead of
  the network;
- `SUBWAY_NOW=<unix seconds>` freezes the clock.

Each can give a sequence, several directories or several times, for watch mode's
refreshes, which `subway follow --watch` is tested with: each read of the trip feeds
takes the next directory, and the clock the time in the same place.

The feature is never enabled in releases: in a binary built without it the variables
do nothing, and an optimized build with it fails to compile (`compile_error!` in
`lib.rs`). Tests that need it are behind `cfg(feature = "test-hooks")`, so a plain
`cargo test` stays offline too.

### Smaller choices

- **Station and schedule data** are compiled in with `include_str!` and parsed once,
  on first use, through `std::sync::LazyLock`. The tables are small, so startup cost is
  negligible. The bundled tables are tab-separated and split by hand; only the xtask
  uses a CSV and zip library.
- **Wrapping keeps badges whole.** A badge's padding is spaces, but those spaces
  belong to the badge. The styled-text type marks a badge as one *atomic* span, and
  wrapping, truncation and trimming treat it as a unit.
- **Watch mode** redraws in place with plain ANSI codes: it moves the cursor up over
  the last frame and clears to the end of the screen. It doesn't switch to the
  alternate screen, so the last board stays visible after Ctrl-C. A frame is cut to a
  row less than the terminal has, since the cursor ends up on the row below it. After
  a resize, or when continuing after Ctrl-Z, the rows on the screen aren't known, so
  the next frame clears the screen and starts at the top. When stdout isn't a
  terminal, or is a legacy Windows console that can't take ANSI codes, each frame is
  printed in full after the last. On Windows consoles, boards are drawn a column
  narrower than the console, which would otherwise wrap a full-width line onto a
  second row.
- **Errors** are `thiserror` enums in the library; each command error knows its
  message and exit code (`commands::error`). Feed failures are shown as short reasons
  such as `timed out` or `HTTP 503`, not error type names.
- **The workspace.** The root `Cargo.toml` is both the workspace and the `subway-cli`
  package. Lints are set once in `[workspace.lints]`, so the xtask crate is held to the
  same rules. Maintenance tools live in `xtask/`, so their dependencies never reach
  the published crate.
