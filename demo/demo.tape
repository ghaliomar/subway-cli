# The demo GIF at the top of the README. Run from the repository's root:
#
#   vhs demo/demo.tape
#
# Needs vhs, subway and the FiraCode Nerd Font. It shows live data, so every
# recording is different: record at a busy time of day, and check that each board
# fits the window before committing the GIF.

Output demo/demo.gif

Require subway

Set Shell "bash"
Set FontFamily "FiraCode Nerd Font Mono"
Set FontSize 22
Set Width 1320
Set Height 1080
Set Padding 32
Set WindowBar Colorful
Set WindowBarSize 44
Set Theme "GitHub Dark"
Set TypingSpeed 45ms
Set WaitPattern /❯/
Set WaitTimeout 30s

# The title card. `card` waits for Enter, so the prompt stays hidden under it.
Hide
Type "source demo/setup.sh && card" Enter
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

# Loose matching, and narrowing a name down.
Hide
Type "caption 'Names are matched loosely, and there are six stations called 86 St.'" Enter
Sleep 300ms
Show
Sleep 500ms
Type "subway 86 st" Sleep 300ms Enter
Wait
Sleep 2.5s
Type "subway 86 st lex" Sleep 300ms Enter
Wait
Sleep 4.5s

# Favorites, with only some lines.
Hide
Type "caption 'Save a favorite, with only the lines you ride.'" Enter
Sleep 300ms
Show
Sleep 500ms
Type "subway fav add work union sq -l 4,5,6" Sleep 300ms Enter
Wait
Sleep 800ms
Type "subway work" Sleep 300ms Enter
Wait
Sleep 4.5s

# Disruptions across the system.
Hide
Type "caption 'Every delay and disruption across the system, right now.'" Enter
Sleep 300ms
Show
Sleep 500ms
Type "subway alerts" Sleep 300ms Enter
Wait
Sleep 4.5s

# Back to the title card, where the GIF starts again.
Hide
Type "card" Enter
Sleep 500ms
Show
Sleep 4s
