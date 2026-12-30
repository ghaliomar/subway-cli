# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/spec/v2.0.0.html). Until 1.0, minor
versions may change the command-line interface.

## [Unreleased]

### Added

- A user guide at <https://ghaliomar.com/subway-cli/>, a book with every command,
  option, setting, config key, exit code and JSON field, and examples of real output
  throughout. It's published with each release.

### Changed

- A station's words, or `subway search`'s, longer than 200 characters, counting the
  spaces between them, are now a usage error (exit 2) that doesn't repeat them, rather
  than a search that could take seconds. A favorite's `station` that long, in its own
  table or in its `stations` list, is skipped or left out with a note, as one without
  a station is, and kept as written when `subway fav` rewrites the file. A favorite's
  name longer than 200 characters is refused by `subway fav add` (exit 2).
- The README is a short introduction that links into the guide, rather than the whole
  manual. The `--json` help of each command points to the guide's JSON chapter, and the
  man page's SEE ALSO to the guide.

### Fixed

- Where the default isn't in the config file and every favorite there is skipped,
  `subway fav list` now says to fix one, then make it the default, or to clear the
  default, as `subway` alone does, in text and JSON. It used to say to make one the
  default once you'd added it.

## [0.3.0] - 2026-12-24

### Added

- A favorite can show several stations, such as the two you choose between on the
  way to work: `subway commute` shows a board for each, one above the other, each
  with its own heading, lines, direction and walking time, all from one fetch, with
  the alerts for all of them once, under the last board, still at most four with
  `+ N more`. `-l` and `-d` apply to every station; `--walk` with a favorite of
  several stations is a usage error (exit 2), since each has its own. It works as the
  default favorite and with `--watch`, whose frame just gets taller. With `--json`,
  the board has a new `boards` field, with each station's `station` and
  `directions`, one entry for a single station too; `station` and `directions` stay
  the first station's, and `alerts` has those of all of them, each once.
  `subway alerts commute` lists the alerts for all of the stations, each once, with
  `--upcoming` too; its JSON has a new `stations` field, each station the list is
  for, while `station` stays the first, and is `null` with `stations` for lines or
  the whole system. `subway fav list` lists each station on a row of its own, and its
  JSON has a new `stations` field on each favorite, with each station's `station`,
  `lines`, `unknown_lines` and `direction`, while the favorite's own fields stay the
  first station's. The stations are listed in a `stations` array of tables in the
  config file (`[[favorites.commute.stations]]`), each with its own `station`,
  `name`, `lines`, `direction` and `walk`, in the order you want them. A favorite of
  one station is still written in its own table, as before. If a favorite has both
  a list and a station in its own table, the list wins, and an entry of the list
  without a `station` is left out, each with a note on stderr, and in the JSON's
  notes; a favorite whose list has no station, such as `stations = []`, is skipped,
  with a note when its name is used and in `subway fav list`, which, if no other
  favorite is left to list, says there are none to list and points to the notes below,
  not that there are none yet. If the default favorite is skipped that way, or has no
  `station` at all, `subway` alone gives the note too, then says the default can't be
  shown (exit 1), rather than that it isn't one of your favorites; `subway fav list`
  notes that it's the default, and `subway fav default` and `subway fav rm` with its
  name give the note, `subway fav rm` saying to delete it from the file. Where the
  default isn't in the file and every favorite there is skipped, `subway` alone says
  so, not that there are none yet. `subway fav add` and `subway fav rm` keep the
  lists, and what's in them that `subway` doesn't read, when they rewrite the file; a
  file written by 0.2.0 that kept such a list as a key it didn't know now reads it.
- `subway fav add commute nassau av -l G --append` adds a station to a favorite,
  after its others, with its own `-l`, `-d` and `--walk`, and says which of how many
  stations it is; the same station with other lines is added as a board of its own.
  A station the favorite has already with the same lines is updated instead: its
  entry is replaced whole, so its direction and walking time are dropped unless given
  again, as in `subway fav add commute bedford av -l L -d up --walk 8 --append`,
  which is how to change one station's walking time. It says whether it added or
  replaced the station. Without a favorite of that name, it saves one; without
  `--append`, `subway fav add` still replaces the favorite whole.
  `subway fav rm commute --station nassau av` removes one station from a favorite; a
  station it doesn't have, or its last one, is an error (exit 1) that says what to do
  instead. A station the favorite has more than once, with other lines, is a usage
  error (exit 2) that lists them, until `-l` picks one:
  `subway fav rm usq --station union sq -l L`.
- With a walking time, from `--walk`, a favorite or the default favorite, the board's
  header says so, dim, before the time: `6 min walk · updated 11:23:55`. A rider who
  saved `walk = 6` long ago now sees why some times are dimmed, and so does one
  without colors (`NO_COLOR`, or output to a file or a pipe), where the dimming
  doesn't show. A favorite of several stations shows each station's own on its
  board, and nothing for a station without one. Where the station's name doesn't fit
  beside both, the walking time moves to the line below, under the time. Without a
  walking time, or with `--walk 0`, the header is as before. The board's JSON has a
  new `walk` field, the walking time in minutes, or `null` without one or with 0,
  and so does each board in `boards`, with its station's own; the top-level one is
  the first station's.
- The board marks a train that hasn't left its first stop on time, so it may not
  come: one still there 5 minutes after it was due to leave if no train has been
  assigned to it, or 10 minutes after in any case, by the time of the MTA's data, so
  data that stops updating doesn't mark more. The MTA's data has scheduled trips
  that no train runs, mostly on the 1 2 3 4 5 6 7, which used to count down to `now`
  and vanish. Their times are dimmed and followed by `?`, as in `9?`, `now?` or
  `next in 52 min?`, which shows without colors too, and keeps the times lined up;
  a board that marks one adds a line under the trains saying what `?` means, once,
  under the last board for a favorite of several stations. They're marked rather than
  hidden, since a few real trains a day leave that late and still come. With
  `--json`, each train has a new `likely_ghost` field, `true` for those.
- `subway union sq --trips` gives each train's trip ID, the MTA's name for its trip,
  such as `063100_6..S01R`, so you can name exactly that train. Each train then has a
  row of its own, with its ID after its time, dim and whole; where the IDs don't fit
  there, as on a narrow terminal, each goes on the line below its row. `next in 52
  min` names the train's ID too. The JSON has always had them, as `trip_id`.
- `subway follow` shows one train on its way, as in `subway follow union sq -l L -d
  down`: how long until it's at your station, where it is now, and the stops around it
  along its line. The line's badge marks the train, at a station or on its way between
  two, as the MTA reports it, not as its predicted times suggest; when the MTA doesn't
  say, neither does the view. Your stop is marked, and stays after the train has left
  it, with the time it did if `subway` was watching. A train waiting at its first stop
  says when it leaves. The stops ahead have the minutes until the train is due there,
  and the next one `due` once that has passed without the train reported there. When the
  train should have left its first stop, or reached its next one, but hasn't, the MTA's
  times for the stops after that often stay put, so those count from now, with the time
  between that the MTA gives, rather than run down while the train stands still. Once
  it's a minute late, they're `3+ min`, at least three, and the summary says why: `late
  leaving 8 Av`, or `late reaching Astor Pl`. So it is for a trip without a train that
  should have left its first stop, and `subway follow` picks a train that can be at your
  stop sooner before it. A Staten Island Railway train's time at its last stop, which
  the MTA's data often has a whole run away, however close it is, is worked out from the
  stop before. The stops it has left are dim. The MTA's data lists only those ahead, so
  `subway` sees them go from one refresh to the next, and when it first finds a train,
  works them out from the trains behind it on the same line, leaving out any they don't
  confirm: there may be few, or none, at first. Stops far from the train and from yours
  aren't shown, but counted, as in `22 stops not shown`, both ahead and behind, as far
  as those are known, unless `--all-stops` asks for them all.
- Pick the train for `subway follow` at a station, a name, a stop ID or a favorite of
  one station, with its line and direction: the next one due there that hasn't already
  left, or `--next 2` for the one after it. The line also tells which station a name
  means, as on the board (see Changed): `subway follow bergen st -l F` is the F's Bergen
  St. If a line stops at none of the stations a name could mean, the error says so,
  with the lines that do stop there, but a train rerouted there can still be followed.
  `-l` and `-d` can be left out where the station has only one line, or trains leaving
  one way; otherwise leaving them out is a usage error (exit 2) that lists the station's
  lines and directions. Without a train to pick, it's an error (exit 1) that says the
  MTA's data lists none, as it may list one later, or that the line's trains end there,
  with a command that follows one on its way there. Or pick it by its trip ID, as
  `--trips` or the board's JSON gives it: `subway follow --trip 068150_L..S`, with a
  station before it to mark as your stop, as if the train were picked there: `subway
  follow 1 av --trip 068150_L..S`; one that isn't in the MTA's feeds, or doesn't stop at
  the station given, is an error (exit 1), and one that isn't a trip ID a usage error
  (exit 2), as are `-l`, `-d` and `--next` with it. Where the MTA's data lists a trip
  twice, the train and its schedule's copy still at its first stop, it follows the
  train. A favorite's saved lines and direction apply unless `-l` or `-d` is given, as
  on its board; a favorite of several stations is a usage error (exit 2) that lists
  them. `follow` reads the config file, as the board does, with the same notes on
  stderr and in `warnings.notes`; the `alerts` setting applies, and with `--watch`,
  `interval`.
- `subway follow` lists the service alerts for the train's line and direction under
  it, as a board does, with `--alerts` and `--no-alerts`: those along the line, those
  at the stops ahead, and service changes at stops the train skips, which the MTA's
  data leaves out of its stops without a word. A feed that's old or couldn't be loaded
  gets a warning only if the train is in it.
- `subway follow` warns, in one line, when the train may not come: when it should have
  left its first stop by now, as the board marks with `?`, or else when no train is
  assigned to its trip yet. Its time is then a `Maybe 8 min`. Without a train, the badge
  is dim, beside `no train yet`, the headline says when the trip is `scheduled to
  leave`, and nothing says that a train is at a stop or has left one, though the MTA's
  data moves some such trips along their schedule. The stops the data drops as it does
  stay, yours too, with when they were due, as a train often comes late and makes them.
- `subway follow --watch` keeps following the train past your station, every 30 seconds,
  `--interval` or the `interval` setting, until its trip ends or, as below, the train
  won't stop at your station, then leaves the last view up and exits 0. From a few stops
  before your station to the third after it, the stops keep their places on the screen
  and the train moves along them. A trip the MTA renames mid-trip, as it sometimes does
  by dropping the end of its ID (`105400_2..N14R` becoming `105400_2..N`), is followed
  under its new ID at once, even if its schedule's copy stays under the old one; so is a
  new train on the same line, express or not alike, and direction, due at one of its
  stops within 2 minutes of it, as when the MTA gives a train a new trip mid-line. Any
  other train that was in the data beside it doesn't take over. A trip has ended if it
  leaves the MTA's data with one or two stops to go, once its last stop is due, or up to
  2 minutes before. Otherwise it's shown where it was last seen, for up to 5 minutes, in
  case it comes back or a train takes over, with how long ago that was and when it was
  expected at your station; then watching ends, saying not to count on it. A train that
  moves to another line's feed is followed there.
- `subway follow` says when the MTA sends a train elsewhere. A train going to another
  last stop than its trip normally does gets a warning under the headline, such as
  `Goes to Ozone Park-Lefferts Blvd this time, not Far Rockaway-Mott Av`, and so does one
  that stops at another platform of your station than its line's, such as `At W 4
  St-Wash Sq it stops on the B D F M platform, not the A C E one`. Both are still
  followed. If a train won't stop at your station any more, the headline says
  `No longer due at` your station, and once that has lasted 2 minutes, `Rerouted ·
  this train won't stop at` it (`Rerouted · won't stop at` it when the next train is
  named beside it); `--watch` then ends, with exit 0. In the JSON,
  `status` is then `"rerouted"`, and `trip.rerouted_from` says where the trip normally
  goes.
- `subway follow` at a station says when the next train on the same line, going the same
  way, is due there: while yours is coming, in a dim line under the track, `Next 6 at your
  stop in 7 min`; once it has left, may not come, is missing or won't stop there, in the
  summary, in place of where yours is, as in `Left 14 St-Union Sq 2 min ago · next 6 there
  in 5 min`. It's the first due after yours, or once yours is no longer the answer, the
  first due from now, by the same rules as `--next`, and never yours under another ID or
  its schedule's copy, though another trip on the same base ID with another shape, as
  `038250_F..N54R` beside `038250_F..N21R`, is. One that may not come is `maybe` so, as in
  `next 6 there, maybe in 5 min`, and one that's late has a `+`, with the minutes that
  following it would show. With a favorite's walking time, it's the next one you can walk
  to in time, by those minutes, so a late one its board dims can be; the train followed is
  still the next due, and a `walk` that isn't valid gets the board's note. Whenever the next
  train is in the summary, the command that follows it with your station marked is under
  the track, as in `subway follow 128 --trip 027200_1..N03R`, by the stop ID of the
  platform it's due at, or `128 --trip 027200_1..N03R` on a narrow terminal, for a trip ID
  that every shell takes as it is; also in the last view of `--watch`, which never
  switches trains by itself. Nothing is said when the line's feed couldn't be loaded,
  rather than something old. The JSON has it as `next_at_station`, with its `trip_id`,
  `time`, `minutes`, `likely_ghost` and `assigned`, or `null`, as it is without a
  station, with `--trip` alone.
- `subway follow --json` prints the train as JSON, one line per refresh with
  `--watch`, as the README describes: its `position`, `at_stop` at the first of its
  `stops`, `on_the_way` to it, or `not_started`, or `null` when the MTA doesn't say;
  the stops it has `passed`, each with the time it left, or `null` if `subway` wasn't
  watching then, as for one worked out from the trains behind; whether a train is
  `assigned` to its trip and whether it's a `likely_ghost`; the `status` of its trip,
  with `missing_since` and `successor_of`; the `alerts`, as the board's JSON has them;
  and in `warnings.failed_feeds`, every feed that failed.
- `subway home -d up --watch --bell 5` rings the terminal's bell when a train on the
  board gets to 5 minutes away, once per train: a prediction going from 5 to 6 and
  back doesn't ring again, and a train already that close when watching starts rings
  at once. With a walking time, from `--walk` or the favorite, the minutes count from
  when you have to leave, so `--walk 6 --bell 2` rings at 8 minutes, looking beyond
  the board's window if it must, and a train you can't walk to in time doesn't ring;
  nor does one marked `?` until it's no longer marked. A trip the MTA renames by
  dropping the end of its ID doesn't ring twice. It needs one direction, from `-d`,
  the favorite or a station at the end of a line, which shows one, at every station,
  each counting its own walking time for a favorite of several; without one, or
  without `--watch`, or with `--json`, it's a usage error (exit 2). `-l` narrows which
  trains count. Refreshing too seldom for the bell's minutes gets a note on stderr.
  The bell is written only when the output is a terminal; what it does, a sound, a
  flash, a notification or a mark on the window, is the terminal's choice, as the
  README says. There, a line under the trains says where it stands, so a muted
  terminal still shows it working: `Bell in 4 min, for the 6 to Pelham Bay Park`, or
  `Bell set for 5 min` with no train coming within reach yet, dim; then, in bold,
  `Bell rang 2 min ago! The 6 to Pelham Bay Park is due in 3 min`, naming the
  soonest still coming when several rang at once, and once they have left, `Bell
  rang 8 min ago! That train has left.` (or `Those trains have left.`), with `Next
  bell in 6 min.` if another train will ring it.

### Changed

- `follow` is a command now, so it can't be a favorite's name: `subway fav add`
  refuses it, as it does the other commands' names. A favorite called `follow`, which
  0.2.0 accepted, is hidden by the command: `subway follow` no longer shows its board,
  and wherever favorites are read, a note on stderr, and in the JSON's notes, says to
  rename it in the config file. If it was the default favorite, `subway` alone says so
  (exit 1) until it's renamed and made the default again.
- `-l` now helps to tell which station a name means, on the board and in `subway
  alerts`, as in `subway follow`: `subway bergen st -l F` is the F's Bergen St, where
  it used to list that and the 2 and 3's, and `subway atlantic av -l Q` is Atlantic
  Av-Barclays Ctr, where it used to show no trains at the L's Atlantic Av. A station
  that the name alone doesn't find has to have a name, or a part of one, that begins
  with it, so `116 st -l A` still lists the three 116 Sts, rather than show Rockaway
  Park-Beach 116 St. With several lines, as in `-l N -l Q`, a station that any of them
  stops at counts. If they stop at several stations the name could mean, only those
  are listed; if at none, it's as before, as a train can be rerouted there, though a
  list of stations now says that the lines don't normally stop at them, and names a
  station where they do whose name has the same words: the A stops at Rockaway
  Park-Beach 116 St. The longer name it suggests typing, such as `86 st sea beach`, is
  one of a station it lists. A station the lines stop at is never changed for another,
  a favorite's name still comes before a station's, and a stop ID always means its own
  station. A favorite written by hand with a name for its `station` rather than a stop
  ID, as `subway fav add` saves, goes by its own `lines` the same way; `-l` only
  chooses the trains shown there. If they leave several stations, the list names the
  favorite, with the command that saves it again by stop ID.
- `subway fav add` goes by `-l` the same way, so it saves the station the board shows
  for the same words: `subway fav add work atlantic av -l Q` saves Atlantic
  Av-Barclays Ctr, where 0.2.0 saved the L's Atlantic Av after a note that the Q
  doesn't normally stop there, and `subway fav add home bergen st -l F` saves the F's
  Bergen St rather than list both. `--append` and `subway fav rm --station` take a
  station written by hand by its name for the one its board shows, and `subway fav rm
  work --station atlantic av` finds Atlantic Av-Barclays Ctr if that's the one `work`
  has, or asks which if it has the L's too (exit 2). `--append` doesn't replace what
  0.2.0 saved with those words, the L's Atlantic Av with the Q, but a note says it's
  still there, with the command that removes it.
- `subway fav add` exits with code 2, not 1, when it refuses an empty name or a
  command's name, such as `subway fav add search …`. That's a usage error, as are the
  other names it refuses. The messages are the same, and nothing is saved, as before.
- `subway fav add` refuses a name that starts with `-`, such as `-w`, with a usage
  error (exit 2), and saves nothing: `subway -w` reads it as an option, and so would
  the commands `subway` suggests with the name in them. It took `subway fav add --
  -w …` to save one.
- `subway fav add "union sq" 635 -l 6` still saves a favorite named like a station,
  but now after a note on stderr: `subway union sq` will now show the favorite, and
  the station is still there by its stop ID, as in `subway R20`, or for a name of
  several stations, such as `86 st`, by the stop IDs `subway search 86 st` lists.
  Favorites are looked up before station names, so the station was hidden without a
  word. Only a new favorite whose name is a station's in full, or a part of one such
  as `union sq` of 14 St-Union Sq, read as `subway search` reads it, so `union
  square` counts too, gets the note: one that only resembles a station's, as `work`
  resembles York St, or is a word of one, as `union`, doesn't, and nor does saving a
  favorite again or adding a station to it.
- `subway fav add` refuses a name that's a stop ID, such as `l08` or `635`, in any
  case, with a usage error (exit 2) saying that a stop ID always means its station,
  and saves nothing, as it refuses a command's name. Such a favorite could never be
  shown by its name, since a typed stop ID now means its station.
- A stop ID typed on the command line always means its station, before any favorite,
  on the board, in `subway alerts` and in `subway follow`, in any case: `subway L08`
  is Bedford Av even with a favorite called `l08`. Favorites still come before
  station names. Stop IDs are the one way to name a station that can't be mistaken
  for another, and commands that `subway` suggests, such as `subway follow L08 -d up`,
  rely on them. A favorite named like a stop ID, which `subway fav add` used to accept,
  is hidden by it: wherever favorites are read, a note on stderr, and in the JSON's
  notes, names it, the stop ID and its station, and says to rename it, as for a
  favorite hidden by a command. Such a favorite can't be the default either: `subway`
  alone says so (exit 1), as does `subway fav default` with its name.
- `subway fav add` refuses a name with a character that doesn't show as itself: a
  control character, a line break, a bidi control, an invisible character, such as
  the zero-width space, a Hangul filler, the soft hyphen, a variation selector where
  it isn't part of an emoji, as after a letter, or any other that Unicode calls default
  ignorable, or a space other than the plain one, such as the no-break space.
  `home` and `home` with a zero-width space showed as two identical rows in `subway
  fav list`, and `subway fav rm` couldn't say which it removed. It's a usage error
  (exit 2) that names each such character by its code point, as in `U+200B`, rather
  than print it, and nothing is saved. The zero-width joiner and non-joiner are still
  accepted, as emoji such as a family and Persian words need them, and so are emoji
  with their variation selector, such as ❤️, keycaps such as 1️⃣, and the flags of
  England, Scotland and Wales. A favorite with such a name already in the config file
  still works.
- A note about a favorite whose name `subway fav add` refuses, written by hand, as
  `-x` or a name with a line break can be, says to rename it in the config file, and
  why, rather than to save it again with `subway fav add`.
- A favorite's `direction` that `subway` can't read, such as `"northbound"`, a typo,
  an empty string or a number, still shows both directions, but now with a note on
  stderr, and in the JSON's notes, wherever the favorite is used without `-d`
  (`subway home`, `subway alerts home`, the default favorite) and in `subway fav
  list`, naming the value and saying how to fix it; for a favorite of several
  stations, it says which station, with the command that saves that station again, its
  lines and walking time included. It used to be ignored without a word. The value
  is still kept as written when the file is rewritten.
- A favorite edited by hand with both a usable `station` and a `stations` that
  `subway` can't use, such as a `[favorites.home.stations]` table rather than an
  array of tables, was shown from its `station` by 0.2.0, which didn't read
  `stations`. Now `stations` wins, so the favorite is skipped, with a note when its
  name is used and in `subway fav list`, until it's fixed.
- A line break in the name of a favorite written by hand is shown as a space in the notes
  about it, so it can't start a line that looks like another note.
- Notes about the config file show at most 60 characters of a value, or of a setting's
  key, with `…` where it's cut, rather than all of a huge one.
- A favorite whose `station` isn't text in quotes, such as `station = 5` or `station =
  ["L08"]`, is still skipped, but now with a note on stderr, and in the JSON's notes,
  when its name is used and in `subway fav list`, saying what it has instead of a
  station and how to fix it. It used to be skipped without a word.
- A config file whose `favorites` isn't a table, such as `favorites = 3`,
  `favorites = ["home"]` or `[[favorites]]`, an easy slip beside
  `[[favorites.commute.stations]]`, now gets a note on stderr, and in the JSON's
  notes, wherever favorites are read (`subway home`, `subway alerts home`, a
  station's board and alerts, `subway` alone with a default, `subway fav list`, and
  `subway fav rm` and `subway fav default` with a favorite's name), saying its
  favorites can't be read and how one should look: a table of its own, named in its
  header (`[favorites.home]`). It used to look as if there were no favorites, and
  only `subway fav add` said why.
  After the note, a favorite's name still matches no station, but the error points
  back to the note; `subway` alone says the default can't be shown, rather than to
  save a favorite, which `subway fav add` can't there; and `subway fav list` says
  there are none to list, rather than none yet, without the note about a default
  that names none of them. `subway fav rm` and `subway fav default` still find no
  favorite of the name, after the note. `[settings]` still applies.
- `-d` in `subway alerts` without a station, a favorite or `-l`, as in `subway alerts
  -d up` or `subway alerts --upcoming -d down`, is now a usage error (exit 2), with
  `--json` too, saying that `-d` needs one of them, as in `subway alerts -l L -d up`.
  It used to list the whole system and drop `-d` without a word, so a rider expecting
  a shorter list might not notice. `-d both`, which narrows nothing, is still
  accepted. The default favorite still doesn't apply to `subway alerts`, so with one
  set, `subway alerts -d up` is an error too.

### Fixed

- A train the MTA sends to another last stop shows where it's really going, on the board
  and in the JSON, rather than where its trip normally goes: an A sent to Lefferts Blvd
  no longer says Far Rockaway. At night, L trains to Manhattan say `8 Av` rather than
  `6 Av`, and the board at 6 Av, which left them out, lists them. Every train to
  Jamaica Center has the same name for it, so they share a row.
- The `subway alerts` command that the board suggests under its alerts can be pasted
  as it is. A favorite's name that isn't a plain word is now quoted for the shell, as
  in `subway alerts 'a;b'`: a name with a `;` or a `$`, which `subway fav add`
  accepts, made a command that failed or ran something else when pasted. A station's
  words are quoted each where they need it, as in `subway alerts w 4 st '&' wash sq`.
  The quotes read the same in POSIX shells and in fish, which reads a backslash in
  single quotes as an escape: so a quote or a backslash goes in double quotes, as in
  `'bob'"'"'s'`. A name that starts with `-`, written by hand, has `--` before it,
  with the options ahead of it, as in `subway alerts -l L -- -x`, where it used to be
  `subway alerts -x -l L`, which reads the name as an option. The commands suggested
  in errors and notes about a favorite are written the same way. Nor is the command
  split over two lines on a narrow terminal, where pasting both would split a name or
  run half a command: when it doesn't fit beside the count, it moves to a line of its
  own, and only one too long for a whole line still wraps.
- On a narrow terminal, `subway search` leaves out the Borough column when the table
  can't fit with every header and word whole, rather than splitting words such as
  `accessible` and `Manhattan` in the middle, as it did at 40 columns since the
  Access column came in 0.2.0. `subway search times sq`, `court sq` and `union sq`
  now fit whole at 40 columns, and only a word too long even without the borough is
  split, such as `Clinton-Washington` in `subway search fulton`. The lines and
  names, or else the stop IDs, still tell stations of the same name apart.
  Terminals wide enough for the table with its headers and words whole show the
  borough as before. The JSON keeps `borough`.

### Security

- Invisible characters are removed from the MTA's alert text, as control characters
  and bidi controls already were: the bidi marks (U+200E, U+200F, U+061C), the
  zero-width characters (U+200B to U+200D, U+2060, U+FEFF), the invisible math
  operators (U+2061 to U+2064) and the Mongolian vowel separator (U+180E). They show
  nothing, but they let two alerts that look the same differ, and can confuse a
  terminal or a screen reader. The text that shows is unchanged, but for an emoji
  joined from others with the zero-width joiner, such as a family, which shows as
  the emoji it's made of. What you typed, such as a favorite's name, keeps its
  zero-width joiners and non-joiners, which join emoji and shape Persian and Indic
  words. In JSON, any such character left in a string is escaped, as a control
  character is (`\u200b`).

## [0.2.0] - 2026-12-19

### Added

- `--json` on `subway <station>`, `subway alerts`, `subway search` and
  `subway fav list` prints JSON instead of the board, the list or the table, for
  scripts, status bars and launchers: one object on one line, the same whatever the
  terminal's width. A board's JSON has each direction's trains, with their times,
  minutes and trip IDs, the next train when none is due in the window, the alerts in
  full, and what the board and stderr warn about. `subway alerts --json` has the
  alerts its list shows, in the same order and groups, each with when it applies and
  its details, and `subway fav list --json` each favorite's station, lines and
  direction, with the lines that don't exist apart, and where the config file is.
  With `--watch`, it prints one line per refresh (JSON Lines), never redrawn in
  place. The README documents every field; the format has a `schema` version, raised
  whenever a field is removed, renamed or changes meaning. Errors are still text on
  stderr, with the same exit codes.

- `--walk 6` on `subway <station>` dims the times of the trains due in less than 6
  minutes, which you can't walk to in time; they stay on the board, in case you run
  for it, and `--window` still counts from now. It takes 0 to 60 minutes; anything
  else is a usage error (exit 2). Dimming needs colors, so without them the board
  looks the same. With `--json`, each train has a new `catchable` field, `false` for
  those the board dims, and always `true` without a walking time. A favorite can save
  one: `subway fav add home bedford av --walk 6` stores `walk = 6`, which `--walk`
  overrides, and `--walk 0` turns it off for one run. Saving the favorite again
  without `--walk` drops it, as it does its lines and direction. `subway fav list`
  shows it with the station, as does its JSON, in a new `walk` field of each
  favorite's `station`. A `walk` in the config file that isn't a whole number from 0
  to 60 is ignored, with a note, and kept as written when the file is rewritten.

- `subway alerts --upcoming` lists the alerts starting in the next 7 days that
  aren't under way yet, such as planned weekend work, under the day each next
  starts, in order of that start, each in full. It covers the whole system, or a
  station or favorite, or the lines given with `-l` (with `-d` for one direction),
  as `subway alerts` does. An alert that recurs is listed once, at its next start,
  with the MTA's words for the rest. `--days N` looks from 1 to 30 days ahead
  instead. With `--json`, the list has the same alerts, each with when it next
  starts, and how many days ahead it looks, in a new `days` field, which is `null`
  without `--upcoming`.

- A `[settings]` table in the config file sets the defaults of `--window`,
  `--interval` and `--no-alerts` for `subway <station>`, so they needn't be typed
  every time: `window = 20`, `interval = 15`, `alerts = false`. An option on the
  command line still wins, `--alerts` over `alerts = false` included. A key that
  isn't a setting, or a setting with a value of the wrong type or out of range, gets
  a note on stderr, and in the JSON's notes, and the built-in default applies.
  `--help` names each setting. If the config file isn't valid TOML, the board's note
  says it's skipping settings as well as favorites.

- `subway fav default home` makes `home` the default favorite, which `subway` alone
  then shows, and show's options work without a station: `subway -w`,
  `subway -d up`, `subway --json`. It's saved as `default = "home"` in the config
  file's `[settings]`; `subway fav default --clear` clears it, `subway fav list`
  marks it, as does the JSON, with a new `default` field on each favorite, and
  removing that favorite with `subway fav rm` clears it too, with a note. Without a
  default, `subway` alone prints the help as before, and options without a station
  are a usage error (exit 2) that says how to set one. A default that names no
  favorite, or one hidden by a command, is an error (exit 1) that says how to fix it.
  A config file that can't be read or isn't valid TOML may name a default, so
  `subway` alone now says what's wrong with it (exit 2) instead of printing the help.
  `subway alerts` without a station still covers the whole system.

- A favorite named after a command, such as one written by hand or saved before a
  release added the command, can't be reached, since the command runs instead.
  Showing a station's trains or alerts, and `subway fav list`, now say so in a note
  on stderr, and in the JSON's notes, until it's renamed.

- `subway search` shows how accessible each station is to riders who need step-free
  access, from the MTA's station data, in a new Access column: `accessible`, `↑ only`
  or `↓ only` for one direction, `partial`, `no`, or `unknown` for a value the MTA
  doesn't document. Any of them can be followed by the MTA's notes, such as
  `↑ only (Uptown local only)`, and when a station's platforms differ, the column
  gives each word with the lines it's for, as at 14 St-Union Sq. It's how the
  station was built, not whether its elevators are working today, which `subway`
  can't see yet, so every search says so in a yellow note on stderr, with a link to
  the MTA's elevator and escalator status; the note can't be turned off.
  `subway search --accessible` lists only the stations accessible on at least one
  line, even if only one way. With `--json`, each station has a new `accessibility`
  field, for the station and each platform, by direction, and the output has
  `warnings` with the note.

- When no train is due within the window, the board says when the next one is, if
  the feeds have one in the next three hours: `No trains in the next 30 min · next in
  52 min`, or past an hour, `· next at 5:22 PM`. With `-l` and `-d`, it's the next
  train they let through, such as the next F express with `-l FX`.

### Changed

- `subway fav add` and `subway fav rm` keep everything in the config file besides
  the favorite they change, such as `[settings]`, tables a later release reads, keys
  and values in a favorite that `subway` doesn't read or can't use, and entries of
  `[favorites]` it doesn't read as favorites; they used to keep only the favorites,
  as `subway` read them, so adding or removing one also rewrote the others' names in
  lowercase, their lines in capitals and their directions as `N` or `S`. Comments
  are still dropped. In the rare case where the file wouldn't read the same written
  back, would grow many times bigger, or has a `favorites` that isn't a table of
  favorites, they leave it as it was and say why.
- `-l` with a line that doesn't exist, such as `-l AX` or a typo, is now a usage
  error (exit 2) that lists the lines there are; it used to show no trains. A
  favorite that already names such a line (by hand, or saved by 0.1.0) still works:
  the line is left out, with a warning when the favorite is used and in `subway fav
  list`, and a favorite left with no real line shows every line.
- Lines named twice count once, with `-l` (`-l 6,6`) and in a favorite
  (`["F", "f"]`).

### Fixed

- `-l FX` now shows the F express in Brooklyn and nothing else, under an `F◆`
  badge; it showed no trains under a grey `FX` badge. `-l 6X` and `-l 7X` do the
  same for the 6 and 7 expresses, and `-l F` still includes the F express. Alerts
  don't tell a route's express from its local, so `subway alerts -l FX` lists the
  F's. Favorites take express lines too.
- `-l` and favorites take the feed's names for the shuttles and the Staten Island
  Railway: `GS`, `FS` and `H` are the S, and `SI` and `SS` are the SIR.
- A favorite's `lines` entries are read as `-l` values are, so `["4 5"]` is the 4
  and the 5, and `[" 4"]` the 4; both showed no trains.
- A line break in a favorite's name or station, written by hand, no longer breaks
  the table of `subway fav list`: it shows as a space, or as where the cell wraps.

### Security

- Usage errors no longer repeat control characters, escape sequences or bidi controls
  from the arguments: `clap` echoes a bad value or an unknown argument as typed, so
  `-d`, `--interval` or `--window` with an escape sequence in its value, or a
  mistyped option with one in it, could retitle or clear the terminal, or reorder the
  text. The new check on `-l` is covered too.

## [0.1.0] - 2026-12-10

The first release of `subway`, NYC Subway arrivals and service alerts in your
terminal, for macOS, Linux and Windows. It's a rewrite in Rust of an earlier
Python tool, whose favorites it reads as they are.

### Added

- `subway <station>`, short for `subway show <station>`, shows the next trains
  at a station in each direction, headed with what the platform signs say, and
  the service alerts that affect them. `-l` and `-d` narrow it to some lines
  and one direction, `--window` sets how many minutes ahead to look, and
  `--no-alerts` leaves the alerts out. A favorite's name works in place of a
  station. If some of the MTA's feeds can't be loaded, the board says which and
  shows the rest; if none can, `subway` says why, such as a timeout, a server
  error or missing CA certificates. Times are New York time, whatever the
  computer's time zone.
- `subway <station> --watch` keeps the board up to date, redrawing it every 30
  seconds, or every `--interval` seconds, until Ctrl-C, which leaves the last
  board on the screen. Service alerts are refreshed every few minutes. If the
  MTA's feeds can't be reached for a while, the board keeps counting down from
  the last data that loaded, says how old it is, and keeps retrying. When the
  output isn't a terminal, each new board is printed after the last.
- `subway alerts` shows service alerts in full, with when they apply and their
  details: for a station or favorite (`subway alerts 86 st lex`), grouped into
  those at the station, along its lines and elsewhere on them; for lines
  (`subway alerts -l 4,5,6`); or, with neither, the disruptions under way across
  the system.
- `subway search <words>` lists the stations that match, with their stop IDs,
  lines and boroughs. Words can be abbreviated or a little misspelled.
- Stations come from the MTA's current station data, so a few names differ
  from the Python version's: the 6's 23 St is now 23 St-Baruch College.
- `subway fav add <name> <station> [-l lines] [-d direction]` saves a station
  under a short name, optionally with some lines and one direction, and
  `subway fav rm <name>` removes one; `subway fav list` lists them. Favorites
  are kept in `~/.config/subway/config.toml` (or under `$XDG_CONFIG_HOME`),
  the same file as the Python version's, and in
  `%APPDATA%\subway\config.toml` on Windows. If the file can't be read or
  isn't valid TOML, `subway <station>` and `subway alerts <station>` say what's
  wrong on stderr and carry on without favorites, while `subway fav` stops
  rather than overwrite it.
- Output is fitted to the terminal's width, or to `COLUMNS` when it isn't a
  terminal, and colored only on a terminal and when `NO_COLOR` isn't set.
- `subway --help`, `subway help <command>` and `subway --version`.
- `subway completions <shell>` prints a completion script for bash, zsh,
  fish, PowerShell or Elvish.
- A man page, `subway.1`, and ready-made completion scripts for each shell,
  for release archives and packages to install.

### Security

- Text from the MTA's feeds is treated as untrusted. Control characters, and
  with them terminal escape sequences, are removed from service alerts and
  route names before anything is shown, so a compromised feed can't retitle
  the terminal, write to the clipboard or clear the screen. Oversized alerts
  are cut down to a sane length.

[Unreleased]: https://github.com/ghaliomar/subway-cli/compare/v0.3.0...HEAD
[0.3.0]: https://github.com/ghaliomar/subway-cli/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/ghaliomar/subway-cli/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/ghaliomar/subway-cli/releases/tag/v0.1.0
