# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/spec/v2.0.0.html). Until 1.0, minor
versions may change the command-line interface.

## [Unreleased]

### Added

- `subway --version` and `subway --help`. The rest of the tool is being ported
  from an earlier Python version.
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
