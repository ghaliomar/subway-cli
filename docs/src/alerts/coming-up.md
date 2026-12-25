# Alerts coming up

`subway alerts --upcoming` lists the alerts that start in the days ahead, such as
planned weekend work, instead of those in effect now, so you can plan a trip:

```sh
subway alerts --upcoming              # across the system, starting in the next 7 days
subway alerts home --upcoming         # for a station or favorite
subway alerts -l 2 --upcoming         # for some lines (-d narrows to one direction)
subway alerts --upcoming --days 3     # 3 days ahead instead of 7 (1 to 30)
```

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway alerts -l 2 --upcoming -->
```text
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
  isn't under way already. An alert in effect now is in `subway alerts` instead,
  even if it happens again later. Urgent kinds count too, if the MTA plans them,
  such as `Delays` from fallen leaves on the Staten Island Railway.
- **What it covers:** without a station or `-l`, the whole system, which makes a
  long list (about 150 lines in the saved alerts); pipe it to `less`. A station or
  favorite, or `-l` with `-d` for one direction, narrows it as for
  [`subway alerts`](the-alerts-command.md), but a station's alerts aren't grouped.
- **Order:** alerts are listed under the day each next starts, in New York time,
  and by start time within that day. Alerts that start at the same time go urgent
  first, then by kind and text.
- **When:** each alert says when it next starts, `from 4:45 AM`, followed by the
  MTA's own words for when it applies, which cover the rest of its periods. An
  alert that recurs, such as every weekend, is listed once, at its next start.

The work that has the downtown 4, 5 and 6 skip 86 St on three weekends has started
already, so it isn't in the list for 86 St, though it happens again next weekend:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway alerts 86 st lex --upcoming -->
```text
$ subway alerts 86 st lex --upcoming
Alerts starting in the next 7 days · 86 St

Sun Nov 15
• Planned   No  5  between E 180 St, Bronx and Bowling Green, Manhattan
            from 7:45 AM · Nov 15, Sunday, 7:45 AM to 10:00 AM
             5  service runs between Eastchester-Dyre Av and E 180 St.
            For service between E 180 St and 149 St-Hostos, take the  2 .
            For service between 149 St-Hostos and Bowling Green, take the  4 .
            Transfer between trains at E 180 St |  2   5  and/or 149 St-Hostos |
             2   4 .
            Note: Bronx-bound  5  service from Bowling Green begins at
            approximately 11 AM.
            What's happening?
            Track maintenance
```

## How far ahead

`--days N` looks N days ahead instead of 7, from 1 to 30. Each day runs to the same
time of day in New York, so a day that crosses a change of clocks is 23 or 25 hours
long. With `--days 1`, the list says "the next 24 hours":

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway alerts -l 7 --upcoming --days 1 -->
```text
$ subway alerts -l 7 --upcoming --days 1
Alerts starting in the next 24 hours · 7
No alerts starting in the next 24 hours.
```

`--days` only goes with `--upcoming`: on its own it's a usage error (exit 2), as is
a number outside 1 to 30.

With `--json`, the list is one object, as for `subway alerts`; [subway alerts
--json](../json/alerts.md#alerts-coming-up) has its fields. When the alerts can't be
loaded, `--upcoming` is an error too, with exit code 1 (see [subway
alerts](the-alerts-command.md#when-alerts-cant-be-loaded)).
