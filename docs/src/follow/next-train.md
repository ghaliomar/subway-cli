# The next train

Picked at a station, `subway follow` also says when the next train on the same line,
going the same way, is due there. So when yours leaves without you, or won't come, you
know what's next.

## While your train is coming

While yours is coming, the next one is in a dim line under the track, as yours is still
the answer:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway follow union sq -l 6 -d down --no-alerts -->
```text
$ subway follow union sq -l 6 -d down --no-alerts
 6   Brooklyn Bridge-City Hall                                  updated 11:23:55
1 min to 14 St-Union Sq · at 23 St-Baruch College

  ○   Grand Central-42 St
  │
  ○   33 St
  │
  ○   28 St
  │
  6   23 St-Baruch College                 train is here
  │
  ◉   14 St-Union Sq               1 min   your stop
  ●   Astor Pl                     2
  ●   Bleecker St                  4
  ●   Spring St                    5
  ●   Canal St                     6
  ●   Brooklyn Bridge-City Hall    8       last stop

Next 6 at your stop in 10 min
```

## Once it's no longer the answer

Once your train has left your stop, may not come, isn't in the MTA's data any more, or
won't stop there, the next one is the answer. The headline then says when it's due, in
place of where your train is: `Left 34 St-Penn Station just now · next 1 there, maybe in
17 min`. Where the headline doesn't name your station, as in `Lost track of this train 1
min ago` or `This train's trip is over`, it's `next 1 at your stop`.

Here an uptown 1 is followed from a minute before it reaches 34 St-Penn Station until it
has left:

<!-- example
run: SUBWAY_FIXTURES=tests/fixtures/follow/1:tests/fixtures/follow/2:tests/fixtures/follow/3 SUBWAY_NOW=1797672514,1797672544,1797672634 subway follow 34 st penn -l 1 -d up --watch --interval 10 --no-alerts
views: 3
-->
```text
$ subway follow 34 st penn -l 1 -d up --watch --interval 10 --no-alerts
 1   Van Cortlandt Park-242 St                                  updated 04:28:34
1 min to 34 St-Penn Station · left 28 St

  ┊   8 stops not shown
  ○   14 St
  │
  ○   18 St
  │
  ○   23 St
  │
  ○   28 St
  1   on its way
  ◉   34 St-Penn Station            1 min   your stop
  ●   Times Sq-42 St                2
  ●   50 St                         4
  ●   59 St-Columbus Circle         6
  ┊   21 stops not shown
  ●   Van Cortlandt Park-242 St    43       last stop

Next 1 at your stop, maybe in 19 min

 1   Van Cortlandt Park-242 St                                  updated 04:29:04
At 34 St-Penn Station now

  ┊   8 stops not shown
  ○   14 St
  │
  ○   18 St
  │
  ○   23 St
  │
  ○   28 St
  │
  1   34 St-Penn Station                    your stop · train is here
  ●   Times Sq-42 St                1 min
  ●   50 St                         3
  ●   59 St-Columbus Circle         5
  ┊   21 stops not shown
  ●   Van Cortlandt Park-242 St    42       last stop

Next 1 at your stop, maybe in 18 min

 1   Van Cortlandt Park-242 St                                  updated 04:30:34
Left 34 St-Penn Station just now · next 1 there, maybe in 17 min

  ┊   8 stops not shown
  ○   14 St
  │
  ○   18 St
  │
  ○   23 St
  │
  ○   28 St
  │
  ○   34 St-Penn Station                    your stop · left 4:30 AM
  1   on its way
  ●   Times Sq-42 St               <1 min
  ●   50 St                         2
  ●   59 St-Columbus Circle         4
  ┊   21 stops not shown
  ●   Van Cortlandt Park-242 St    41       last stop

To follow the next one: subway follow 128 --trip 027200_1..N03R
```

The train followed is still the same 1, on its way to Times Sq. `subway follow` never
switches to another train by itself, not even with `--watch`. Instead, it gives you the
command that follows the next one.

## The command to follow it

Whenever the next train is in the headline, the command that follows it is under the
track, dim: `To follow the next one: subway follow 128 --trip 027200_1..N03R`. It marks
your station by the stop ID of the platform the train is due at, which always means its
station. Run it, and you follow that train, with the same station as your stop.

That next 1 has no train assigned yet, so it [may not come](late-and-maybe.md) either, and
its own view gives the one after it. The 6 in
[Trains that may not come](late-and-maybe.md#trains-that-may-not-come), which should have
left its first stop by now, gives `subway follow 635 --trip 130600_6..N` for the next 6.
That one is real, at Canal St, 5 minutes from 14 St-Union Sq:

<!-- example: SUBWAY_FIXTURES=tests/fixtures/ghosts SUBWAY_NOW=1797648452 subway follow 635 --trip 130600_6..N --no-alerts -->
```text
$ subway follow 635 --trip 130600_6..N --no-alerts
 6   Parkchester                                                updated 21:47:32
5 min to 14 St-Union Sq · at Canal St

  ○   Brooklyn Bridge-City Hall
  │
  6   Canal St                             train is here
  │
  ●   Spring St                    1
  │
  ●   Bleecker St                  2
  │
  ●   Astor Pl                     3
  │
  ◉   14 St-Union Sq               5 min   your stop
  ●   23 St-Baruch College         7
  ●   28 St                        8
  ●   33 St                        9
  ┊   22 stops not shown
  ●   Parkchester                 49       last stop

Next 6 at your stop, maybe in 7+ min
```

Where the words and the command don't fit on one line, the words go on the line above.
On a narrow terminal, only what comes after `subway follow` is given, and if even that
doesn't fit, nothing is, as a command cut short would follow nothing, or worse:

<!-- example: COLUMNS=32 SUBWAY_FIXTURES=tests/fixtures/ghosts SUBWAY_NOW=1797648452 subway follow union sq -l 6 -d up --next 2 --no-alerts -->
```text
$ subway follow union sq -l 6 -d up --next 2 --no-alerts
 6   Parkchester        21:47:32
Maybe 7+ min to 14 St-Union Sq
next 6 there in 5 min
⚠ It should have left by now, so
  it may not come

  6   Brookly…      no train yet
  │
  ●   Canal St   2?
  ┊   3 stops not shown
  ◉   14 St-U…   7? min  your s…
  ●   23 St-B…   9?
  ●   28 St     10?
  ●   33 St     11?
  ┊   22 stops not shown
  ●   Parkche…  52?

To follow the next one:
635 --trip 130600_6..N
```

The command is given only for a trip ID of letters, digits, `_` and `.`, as all of the
MTA's are, which every shell takes as it is. The
[JSON](../json/follow.md#next_at_station) has the trip ID of
the next train in any case, in `next_at_station.trip_id`.

With `--watch`, the command is also in the last view, the one left on the screen when
watching ends.

## Which train is next

The next train is counted as [`--next`](picking.md#which-train-is-next) counts trains:
among those due at your station in the next three hours that haven't left it yet, in the
order of the times `subway follow` shows.

- While yours is coming, it's the first due after yours.
- Once yours is no longer the answer, it's the first due from now. That can be one due
  there before yours, as when yours may not come.
- It's never your own train under another ID. The MTA sometimes renames a trip by
  dropping the end of its ID, so the bare base of a trip ID, such as `105400_2..N` for
  `105400_2..N14R`, is the same trip renamed, or its schedule's copy. But another trip on
  the same base with a different ending, such as `038250_F..N54R` beside
  `038250_F..N21R`, is another train, and can be the next one.

A next train that [may not come](late-and-maybe.md#trains-that-may-not-come) is `maybe`
so, as in `next 6 there, maybe in 5 min`, as yours would be if you followed it. One that's
[late](late-and-maybe.md#late-trains) has a `+`: at least that many minutes. Its minutes
are the ones `subway follow` shows once you follow it.

The next train is worked out again at each refresh. When the MTA's data for the line
can't be loaded, nothing is said of it rather than something old. Where the data lists
no other train on the line due at your station, nothing is said either, and the JSON's
`next_at_station` is `null`. Without a station, as with `--trip` alone, there's no next
train.

## Walking time

With a [favorite](../favorites.md) that saves a walking time, the next train is the next
one you can walk to in time: due in that many minutes or more, as `subway follow` shows
it. The train you follow is still the next one due, whatever the walk.

With a 12-minute walk saved, the 6 due at 14 St-Union Sq in 10 minutes is too soon, so the
next train is the one after it:

<!-- example
setup: subway fav add lex union sq -l 6 -d down --walk 12
run: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway follow lex --no-alerts
-->
```text
$ subway follow lex --no-alerts
 6   Brooklyn Bridge-City Hall                                  updated 11:23:55
1 min to 14 St-Union Sq · at 23 St-Baruch College

  ○   Grand Central-42 St
  │
  ○   33 St
  │
  ○   28 St
  │
  6   23 St-Baruch College                 train is here
  │
  ◉   14 St-Union Sq               1 min   your stop
  ●   Astor Pl                     2
  ●   Bleecker St                  4
  ●   Spring St                    5
  ●   Canal St                     6
  ●   Brooklyn Bridge-City Hall    8       last stop

Next 6 at your stop in 18 min
```

Without the walk, it's the one in 10 minutes, as in [the first example](#while-your-train-is-coming).

A late train counts from now, as `subway follow` shows it, so the next train can be one
that its board dims by the MTA's time, though it can't be there that soon. A `walk` that
isn't valid gets the board's note on stderr, and doesn't count. There's no `--walk`
option for `follow`.
