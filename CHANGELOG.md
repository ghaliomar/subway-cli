# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/spec/v2.0.0.html). Until 1.0, minor
versions may change the command-line interface.

## [Unreleased]

### Added

- `subway --version` and `subway --help`. The rest of the tool is being ported
  from an earlier Python version.
- `subway <station>`, short for `subway show <station>`, shows the next trains
  at a station in each direction, headed with what the platform signs say, and
  the service alerts that affect them. `-l` and `-d` narrow it to some lines
  and one direction, `--window` sets how many minutes ahead to look, and
  `--no-alerts` leaves the alerts out. A favorite's name works in place of a
  station. If some of the MTA's feeds can't be loaded, the board says which and
  shows the rest.
- `subway <station> --watch` keeps the board up to date, redrawing it every 30
  seconds, or every `--interval` seconds, until Ctrl-C, which leaves the last
  board on the screen. Service alerts are refreshed every few minutes. When the
  output isn't a terminal, each new board is printed after the last.
- `subway search <words>` lists the stations that match, with their stop IDs,
  lines and boroughs. Words can be abbreviated or a little misspelled.
- `subway fav add <name> <station> [-l lines] [-d direction]` saves a station
  under a short name, optionally with some lines and one direction, and
  `subway fav rm <name>` removes one; `subway fav list` lists them. Favorites
  are kept in `~/.config/subway/config.toml` (or under `$XDG_CONFIG_HOME`),
  the same file as the Python version's, and in
  `%APPDATA%\subway\config.toml` on Windows.
- `subway completions <shell>` prints a completion script for bash, zsh,
  fish, PowerShell or Elvish.
