# Data sources and attribution

`subway` uses the MTA's open data, listed on the
[MTA's developer pages](https://www.mta.info/developers) and subject to the MTA's
[terms and conditions](https://www.mta.info/developers/terms-and-conditions).

## Where each part comes from

- **Train arrivals:** the MTA's eight GTFS-realtime subway feeds, fetched live. All
  eight are fetched on every refresh, so a rerouted train shows up wherever it stops.
- **Service alerts:** the MTA's subway alerts feed, fetched live.
- **Stations:** the MTA's
  [Subway Stations](https://data.ny.gov/Transportation/MTA-Subway-Stations/39hk-dx4f/about_data)
  dataset on data.ny.gov, bundled with `subway`: station names, stop IDs, lines,
  boroughs, routes and accessibility.
- **Direction labels:** a table kept with `subway`, matched to what the platform signs
  say, since the dataset's own labels are mostly generic ("Uptown", "Outbound").
- **Destinations and stop names:** the MTA's static GTFS subway schedule, from which
  `subway` bundles each trip pattern's destination and every stop's name. A train
  sent elsewhere, or on a pattern the schedule doesn't have, shows the last stop its
  live data lists.

The addresses `subway` fetches from are in
[Files and network](files-and-network.md#network).

## What's bundled, and how it's kept up to date

The station, stop, destination and direction-label tables are compiled into
`subway`, so it needs nothing but the live feeds at run time. They're as current as
the release you have. Version 0.3.0 carries:

| Table | From | Version |
|---|---|---|
| Stations | data.ny.gov, MTA Subway Stations (39hk-dx4f) | updated 2026-12-18 |
| Destinations and stop names | MTA static GTFS, regular subway schedule | `20261028-fall-2026-pick-with-long-term-supplements` |
| Direction labels | kept by hand, from the platform signs | |

The maintainer refreshes the tables from the MTA's current data with
`cargo xtask refresh-data`, reviews the changes, and ships them in the next release, so
[updating](../install.md) `subway` updates them. A check runs every week against the
MTA's live feeds and current files, and opens an issue when something `subway` relies
on has changed. [CONTRIBUTING.md](https://github.com/ghaliomar/subway-cli/blob/main/CONTRIBUTING.md#bundled-data)
explains both.

Accessibility is shown as the MTA's station data has it: how each station was built.
`subway` can't see elevator or escalator outages; see
[Accessibility](../board/accessibility.md#what-the-data-doesnt-say) and the MTA's
[elevator and escalator status](https://www.mta.info/elevator-escalator-status).

## The MTA's predictions

Arrival times are the MTA's predictions, and can be wrong or change. A train `subway`
marks with `?` is one the MTA's data lists but that may not come; see
[Trains that may not come](../board/reading.md#trains-that-may-not-come).

This project isn't affiliated with or endorsed by the MTA.
