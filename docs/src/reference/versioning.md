# Versioning and the public interface

`subway --version` says which version you have. Each version's changes are in the
[changelog](https://github.com/ghaliomar/subway-cli/blob/main/CHANGELOG.md).

## Semantic versioning

Versions follow [Semantic Versioning](https://semver.org/): a version is
`MAJOR.MINOR.PATCH`, as in `0.3.0`. `subway` is before 1.0, so a minor version, such as
0.4.0, may change the command line.

## The public interface

`subway`'s public interface is made up of these. Versions change them only as above,
and the changelog lists the changes:

- the command line: the [commands and options](commands.md) and what they accept;
- the [config file](../config.md)'s format;
- the [exit codes](exit-codes.md);
- the [JSON output](../json.md), from `--json`.

The text written for people, such as the board, messages and notes, isn't on that
list: its wording and layout can change in any version, to read better. Scripts
should read the JSON and the exit codes, not the text. The Rust library inside the
crate isn't public either, and can change in any release.

A newer version reads the config files older ones wrote. Where an upgrade changes how
something in the file is read, the changelog says so, and
[From 0.2.0 or 0.1.0](../config/rewrites.md#from-020-or-010) lists the changes since
0.2.0.

## The JSON schema

Every JSON object `subway` prints has a `schema` field, the format's version, now `1`.

- New fields can be added without changing it, so ignore fields you don't know.
- Removing or renaming a field, or changing what one means, raises it, with a note in
  the changelog.
- A field with no value is `null`, never left out.

A failed feed's `reason` is written for people, and can change; match on `feed`
instead. See [JSON output](../json.md) for every field.

## Releases

Only the maintainer makes releases. Merging to `main` publishes nothing; pushing a
version tag, `vX.Y.Z`, does:

1. A release pull request moves the changelog's `Unreleased` section under the new
   version and sets the version in `Cargo.toml`.
2. The maintainer tags the merge commit on `main` and pushes the tag.
3. The release workflow checks the tag, runs the tests, and builds the archives and
   installers for every platform.
4. Once the maintainer approves, it creates the
   [GitHub release](https://github.com/ghaliomar/subway-cli/releases), with build
   provenance attestations for its files, then updates the Homebrew tap and publishes
   the crate to [crates.io](https://crates.io/crates/subway-cli).

A tag such as `v0.4.0-rc.1` makes a pre-release, on GitHub only: Homebrew, crates.io
and this book get only full releases. The book is published from each one, so it
describes the latest full release.

While `subway` is on 0.x, only the latest release gets security fixes; see
[SECURITY.md](https://github.com/ghaliomar/subway-cli/blob/main/SECURITY.md). The
whole release process is in
[CONTRIBUTING.md](https://github.com/ghaliomar/subway-cli/blob/main/CONTRIBUTING.md#releases).
