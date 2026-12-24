# The demo GIF at the top of the README. Run from the repository's root:
#
#   vhs demo/demo.tape
#
# Needs vhs, subway, cargo and the FiraCode Nerd Font. It shows live data, but for the
# follow scene, which replays recorded snapshots, so every recording is different:
# record at a busy time of day, and check that each board fits the window before
# committing the GIF.

Output demo/demo.gif

Require subway

Set Shell "bash"
Set FontFamily "FiraCode Nerd Font Mono"
Set FontSize 22
Set Width 1450
Set Height 1080
Set Padding 32
Set WindowBar Colorful
Set WindowBarSize 44
Set Theme "GitHub Dark"
Set TypingSpeed 45ms
Set WaitPattern /❯/
Set WaitTimeout 30s

# The title card. `card` waits for Enter, so the prompt stays hidden under it. The
# setup builds subway with test hooks for the follow scene, which can take a while.
Hide
Type "source demo/setup.sh" Enter
Wait@600s
Type "card" Enter
Sleep 1s
Show
Sleep 4s

# A station's board: both directions, under the platform signs, and its alerts.
Hide
Enter
Type "caption 'Name a station. No quotes needed.'" Enter
Sleep 300ms
Show
Sleep 500ms
Type "subway union sq" Sleep 300ms Enter
Wait
Sleep 6s

# Loose matching, and letting the line pick the station.
Hide
Type "caption 'Names are matched loosely. There are six stations called 86 St: a line picks one.'" Enter
Sleep 300ms
Show
Sleep 500ms
Type "subway 86 st" Sleep 300ms Enter
Wait
Sleep 2.5s
Type "subway 86 st -l 6" Sleep 300ms Enter
Wait
Sleep 4s

# One train along its line, refreshing, with the next one after it. This scene replays
# three recorded snapshots (see setup.sh), so the train moves; the recording is hidden
# while --watch waits its 30 seconds between refreshes, so they come seconds apart.
Hide
Type "replay && caption 'Follow one train along its line, and see when the next one comes.'" Enter
Sleep 300ms
Show
Sleep 500ms
Type "subway follow 86 st -l 6 -d up --watch" Sleep 300ms Enter
Sleep 3.5s
Hide
Sleep 27s
Show
Sleep 3.5s
Hide
Sleep 27s
Show
Sleep 4s
Ctrl+C
Wait
Hide
Type "live" Enter
Sleep 300ms
Show

# A favorite of two stations, each with its own line, direction and walking time.
Hide
Type "caption 'Save the stations you ride as one favorite, with your lines, direction and walk.'" Enter
Sleep 300ms
Show
Sleep 500ms
Type "subway fav add commute bedford av -l L -d up --walk 6" Sleep 300ms Enter
Wait
Sleep 600ms
Type "subway fav add commute nassau av -l G -d down --append" Sleep 300ms Enter
Wait
Sleep 600ms
Type "subway commute" Sleep 300ms Enter
Wait
Sleep 5s

# The alerts for a line in full: delays, and trains sent elsewhere. (`subway alerts`
# alone lists the disruptions across the system, but on a bad day they don't fit.)
Hide
Type "caption 'Delays and service changes for your lines, in full.'" Enter
Sleep 300ms
Show
Sleep 500ms
Type "subway alerts -l F" Sleep 300ms Enter
Wait
Sleep 6s

# Back to the title card, where the GIF starts again.
Hide
Type "card" Enter
Sleep 500ms
Show
Sleep 4s
