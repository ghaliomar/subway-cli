# Service alerts

The MTA publishes service alerts for the subway: delays, planned work, skipped
stops, reduced service, station notices. `subway` reads them from the MTA's public
alerts feed, which needs no key, and shows them in four places:

- under every board, the few that matter for the station and lines you're
  looking at, each cut to 2 lines;
- under a train you follow, those for its line and direction and the stops
  still ahead of it;
- in full with `subway alerts`, for a station, a favorite, some lines, or the
  whole system;
- for the days ahead with `subway alerts --upcoming`, such as planned weekend
  work.

```sh
subway 86 st lex             # a board, with its alerts at the end
subway alerts 86 st lex      # every alert for the station, in full
subway alerts -l 7 -d down   # for some lines, one direction
subway alerts                # what's going wrong across the system right now
subway alerts --upcoming     # what starts in the next 7 days
```

## In this chapter

- [Alerts under boards and trains](alerts/under-boards-and-trains.md): which alerts
  a board or a followed train shows, what each line says, the `⚠` after a
  direction's heading, `+ N more`, and `--no-alerts`.
- [subway alerts](alerts/the-alerts-command.md): the full list for a station, a
  favorite, some lines or the whole system, and how to read an alert in full.
- [Alerts coming up](alerts/coming-up.md): `--upcoming` and `--days`.
- [How alerts are chosen](alerts/how-it-works.md): which alerts count for a station,
  a line or a train, when an alert applies, what its label means, and how the MTA's
  text is cleaned.

## When something goes wrong

The alerts come from their own feed, so they can fail on their own. A board or a
followed train still shows its trains, ends with `⚠ Couldn't load service alerts`
and the reason, and exits 0. Without them `subway alerts` has nothing to show, so
it treats this as an error (exit 1). `subway alerts` exits 2 for a usage error, such as
`-d` with neither a station nor `-l`; [Exit codes](reference/exit-codes.md) has
every case.

For scripts, `subway alerts --json` prints the list as one object ([subway alerts
--json](json/alerts.md)), and the JSON of a board ([subway show
--json](json/show.md#alerts)) or a followed train ([subway follow
--json](json/follow.md#alerts)) has every alert in full.
