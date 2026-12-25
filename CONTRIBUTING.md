# Contributing

Thanks for your interest in `subway`. This page covers setting up, running the
checks, working with the tests and their fixtures, writing the user guide, and how
commits and pull requests are put together. [ARCHITECTURE.md](ARCHITECTURE.md)
explains how the code is organized and why.

To report a security problem, don't open an issue: see [SECURITY.md](SECURITY.md).

## Setup

You need:

- **Rust**, at least the version in `rust-version` in [Cargo.toml](Cargo.toml)
  (currently 1.100). With [rustup](https://rustup.rs/), the latest stable is fine.
- **A C compiler.** The TLS library (aws-lc-rs) builds some C code. That means Xcode's
  command-line tools on macOS (`xcode-select --install`), `gcc` or `clang` on Linux
  (`build-essential` on Debian and Ubuntu, `gcc musl-dev` on Alpine), and the MSVC
  Build Tools on Windows. Nothing else: no CMake, NASM or `protoc`.

Then:

```sh
git clone https://github.com/ghaliomar/subway-cli
cd subway-cli
cargo run -- union sq
```

For the checks below you also need two cargo tools:

```sh
cargo install --locked cargo-deny cargo-insta
```

## Checks

CI runs these on every pull request, and all of them must pass before anything is
merged. Run them before you push:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --all-features --locked
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --all-features --locked
cargo deny --all-features --workspace check
cargo publish --dry-run --locked -p subway-cli
```

The last one packages the crate as crates.io would get it and builds it on its own; it
needs no account or token, and uploads nothing.

CI runs the tests on Linux, macOS and Windows, and once more with the minimum Rust
version (`cargo +1.100 test --workspace --all-features --locked`, with the version
read from `rust-version`). It also runs clippy and the tests without `--all-features`,
as users build `subway`. A final job, `CI passed`, succeeds only if every other job
did; it's the check branch protection requires.

A few things the checks enforce that are worth knowing up front:

- **Everything is documented**, private items included (`missing_docs` and Clippy's
  `missing_docs_in_private_items`). Doc comments explain why, not what. Write module
  docs for a Rust developer who doesn't know the subway, and link items with rustdoc
  links (`` [`Complex`] ``) so `cargo doc` catches broken ones.
- **Clippy's `pedantic` lints** are on, and **unsafe code is forbidden**.
- **`cargo deny`** checks dependencies for security advisories, licenses compatible
  with MIT, and duplicate versions. A new dependency needs a good reason; say why in
  its commit.

CI runs on pull requests from outside contributors only after the maintainer
approves the run, so expect a short wait before the first one.

### Rule IDs in comments

Some doc comments and tests cite rule IDs such as `ARR-4` or `STN-6`. They point to
the maintainer's checklist of the tool's behavior, which isn't published. Every
citation also says the rule in words, so you never need the checklist to follow the
code. You don't need to add IDs to your own changes.

## Tests

Tests never touch the network. The core modules take their data and the current time
as arguments, so most tests just call them with saved data.

| Kind | Where |
|---|---|
| Unit tests | `#[cfg(test)] mod tests` at the bottom of each module |
| Doc tests | `///` examples on small functions; they're documentation too |
| Integration tests | `tests/*.rs`, running saved feeds through arrivals, alerts and rendering |
| Snapshot tests | `tests/render.rs` and `tests/cli.rs`, with [`insta`](https://insta.rs/) |
| Golden-file tests | `tests/*_golden.rs`, checking many cases against `tests/golden/` |
| Command-line tests | `tests/cli.rs`, running the real `subway` binary |
| Watch mode tests | `tests/watch.rs`, running `subway --watch` on a pseudo-terminal (Unix), with a model terminal in `tests/support/` |
| Book examples | `tests/book_examples.rs`, running every example in the book and the README again (see [Examples in the book](#examples-in-the-book)) |

### Fixtures

`tests/fixtures/` holds saved copies of the MTA's real feeds: three trip feeds
(`gtfs.pb`, `gtfs-l.pb`, `gtfs-nqrw.pb`) and the alerts feed (`alerts.json`). Tests
freeze the clock at the newest feed's timestamp, so every train in them is still to
come. Fixtures are compared byte for byte, and `.gitattributes` keeps Git from
changing their line endings.

The maintainer refreshes these files. A refresh changes many snapshots and golden
files, so it's a deliberate change of its own.

`tests/fixtures/ghosts/` holds one more set, a snapshot of the `1 2 3 4 5 6 7 S`, `L`
and `A C E` feeds taken from a 24-hour recording because it shows trains that never
leave their first stop, which the main fixtures don't. `tests/ghosts.rs` says where
the files come from and what they show. Like the others, they're kept as recorded.

`tests/fixtures/follow/` holds five snapshots of the `1 2 3 4 5 6 7 S` feed from the
same recording, a refresh each, for `subway follow --watch`: `1/`, `2/` and `3/`, in
order, in which one trip is renamed, another leaves the feed and comes back, and a train
arrives at a stop and leaves it, and `4/` and `5/`, two consecutive refreshes in which a
train gets a new trip altogether. `tests/follow.rs` says which files they are and what
they show. Its folders with names, such as `unassigned/`, hold a few refreshes each of one
feed, cut to some of the trips on one route in one direction, each as recorded;
the tests in `src/trips.rs` and `src/arrivals.rs` say what they show. Neither this set
nor `ghosts/` has an `alerts.json`, so a test that runs `subway` on them leaves the
alerts out with `--no-alerts`, unless it's about alerts that don't load.

`tests/fixtures/last-stops/` holds feeds from recordings, cut to a few trips, each as
recorded, whose last stop isn't what their trip ID or the end of their list says.
`tests/last_stops.rs` says which they are.

`tests/fixtures/config/` holds config files `subway` must keep reading, since 0.1.0
users have files like them. `tests/config_files.rs` checks that each reads as the
favorites it was written for, and that `subway` writes exactly the same text for them,
but for the header comment at the top, which says more than 0.1.0's.
`emoji.toml` is the exception: its emoji are escaped as JSON surrogate pairs, which
TOML forbids, so `subway` must report it as malformed, and writes TOML's 8-digit
escape for the same favorites instead. Don't change these files to make a test pass:
a file that no longer reads the same is a file some user can no longer read.

### Snapshots

`tests/render.rs` draws the fixture boards and alert lists at several widths, and
`tests/cli.rs` records what some commands print, exit code and stderr included, and
the JSON that `--json` prints, laid out over several lines so it can be read. Both
compare the output with the snapshots in `tests/snapshots/`. When a change alters the
output on purpose, the test fails and `insta` saves the new output next to the old.
Review it with:

```sh
cargo insta review
```

Accept what's right, and commit the updated snapshots in the same commit as the change
that caused them.

### Golden files

Some tests check many cases at once against expected results kept as text in
`tests/golden/`, one line per case, or a `scenario` line followed by its results:

- `stations.tsv`: search and resolve results for about 1,200 queries
  (`tests/stations_golden.rs`)
- `arrivals.tsv`: arrivals at several stations, with line, direction and window
  filters (`tests/arrivals_golden.rs`)
- `alerts.tsv` and `alert-relevance.tsv`: how each alert is parsed, classified and
  timed, and which alerts concern a station or lines (`tests/alerts_golden.rs`)

A failing test lists every case that differs. The alert tests first check that their
file has as many lines as they produce, and stop there if it doesn't, as when
`alerts.json` has gained or lost an alert. When a change alters the results on
purpose, have the test rewrite its file from what the code now gives, then review the
diff and commit it in the same commit as the change:

```sh
SUBWAY_UPDATE_GOLDEN=1 cargo test --all-features --test stations_golden
git diff tests/golden/
```

Only the value `1` rewrites the files, and a test that rewrites its file passes
without checking anything. Any other value, `0` included, checks as usual. Where the
`CI` environment variable is set, `1` is an error, so CI always checks.

To add a case, add what it asks with the results left empty (in `stations.tsv`, a
query followed by two tabs; in `arrivals.tsv` and `alert-relevance.tsv`, a
`scenario` line), and rewrite the file the same way. `alerts.tsv` has a line for each
alert in `tests/fixtures/alerts.json`, so its cases come from the fixture, not from
lines added by hand. Don't edit the results by hand.

### Test hooks for the command-line tests

`tests/cli.rs` runs the real binary, which would normally fetch live data. Built with
the `test-hooks` Cargo feature, the binary reads two environment variables:

- `SUBWAY_FIXTURES=<dir>`: read the trip feeds from `<dir>/<feed>.pb` and the alerts
  from `<dir>/alerts.json` instead of the network. A feed without a file is left out.
  To make a source fail, a test changes its file: a file that doesn't parse fails as
  `bad data`, and a missing `alerts.json` fails as `no connection`.
- `SUBWAY_NOW=<unix seconds>`: freeze the clock.

For watch mode, each can give a sequence: `SUBWAY_FIXTURES` several directories,
separated as in `PATH` (`:`, or `;` on Windows), and `SUBWAY_NOW` several times,
separated by commas. Each refresh reads the trip feeds from the next directory, with
the clock at the time in the same place; past the end of either list, its last stays.
The alerts always come from the first directory.

`--all-features`, as in the commands above, turns the feature on. Without it, the tests
that need it are skipped, and the rest still pass offline. The feature is for tests
only: an optimized build with it fails to compile, so it can't reach a release. You
can use it by hand too:

```sh
SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 NO_COLOR=1 \
  cargo run --features test-hooks -- union sq
```

The command-line tests run `target/debug/subway`, and a build with other features
replaces that file. So if `cargo build` or `cargo run` without the feature runs while
the tests do, in another terminal for example, the tests can end up running a binary
without the hooks. It then ignores `SUBWAY_FIXTURES` and `SUBWAY_NOW` and fetches live
data, and the tests that compare its output, such as `board_snapshots` and
`alert_list_snapshots` in `tests/cli.rs`, fail with live trains in their diffs. That
isn't your change: run the tests again once the other build is done, which builds the
binary with the hooks again. To keep a build out of the tests' way, give it its own
directory, as in `cargo run --target-dir target/live -- union sq`.

The command-line tests also point the config directory (`XDG_CONFIG_HOME`, or
`APPDATA` on Windows) at a temporary directory, so they never touch your favorites.

## Bundled data

The binary carries these tables in `data/`:

- `stations.csv`: the stations, one row per platform, from the MTA's "MTA Subway
  Stations" dataset on data.ny.gov, with the direction labels from
  `direction-labels.tsv`. It keeps the dataset's accessibility columns, `ADA`, `ADA
  Northbound`, `ADA Southbound` and `ADA Notes`, as published, except that a `NaN`
  note, the dataset's way of writing none, is left empty.
- `direction-labels.tsv`: what the platform signs say for each direction, by stop ID,
  kept by hand. The MTA's own labels are mostly generic ("Uptown", "Outbound"). To fix
  or add a label, edit this table to match the signs, then regenerate as below.
- `headsigns.tsv` and `stops.tsv`: where each trip shape is going, and every stop's
  name, built from the MTA's static GTFS schedule.

`station-labels-upstream.tsv` isn't compiled in: it holds the MTA's own labels as of
the last refresh, for the live check below.

To regenerate everything but the label table from the MTA's current data:

```sh
cargo xtask refresh-data
```

It downloads the MTA's regular subway GTFS and its station data, rewrites
`headsigns.tsv`, `stops.tsv`, `stations.csv` and `station-labels-upstream.tsv`, and
prints a summary of what changed. It also warns about any stop the label table is
missing, which gets the MTA's label until you add it, and any it lists that the MTA
no longer has, and about accessibility values that are outside the dataset's data
dictionary or disagree with each other, or notes over 100 characters. A value with a
control character, a line break, a bidi control or an invisible character such as a
zero-width space is an error, and nothing is written. `--from <zip>` and
`--stations-from <csv>` read copies you already have instead. The diff is readable:
review it, run the tests (snapshots and golden files may change where names, routes
or headsigns did), and commit it like any other change. Don't edit the generated files by hand.

To find out whether the MTA has changed anything `subway` relies on:

```sh
cargo xtask live-check
```

It fetches the MTA's live feeds and checks that they parse, that busy stations have
trains due and that the alert fields `subway` reads are there. Then it compares the
bundled data with the MTA's current files, without changing anything, and says what
differs: the schedule tables, the station list, and the MTA's direction labels against
`station-labels-upstream.tsv`. A changed MTA label is worth a look at the signs, in
case `direction-labels.tsv` should follow; standing differences between the MTA's
labels and ours aren't reported. It exits with an error if any check fails or finds a
difference.
A workflow runs it every week and opens an issue when it fails, or comments on the
one already open.

`cargo xtask --help` lists the maintenance commands.

## Minimum Rust version

The minimum supported Rust version is a **recent stable** release, set in
`rust-version` in `Cargo.toml`. It's raised whenever a newer release has something
worth using, with a note in CHANGELOG.md. The MSRV job in CI tests with exactly that
version, so the number stays honest. You can use anything the current minimum supports.
If your change needs a newer release, raise `rust-version` in the same pull request,
with a CHANGELOG note, and say why.

## Docs

The user guide is a book made with [mdBook](https://rust-lang.github.io/mdBook/),
published at <https://ghaliomar.com/subway-cli/>. Its chapters are Markdown files in
`docs/src/`, in the order `docs/src/SUMMARY.md` lists them. `book.toml` configures
the book, and `docs/theme/landing.css` styles its front page, `docs/src/index.md`.
The README stays a short introduction that links into the book; this file and
ARCHITECTURE.md stay where they are, and the book links to them.

To preview it, install mdBook 0.5.4, the version CI uses, then build the book and
open `book/index.html` in a browser:

```sh
cargo install --locked --version =0.5.4 mdbook
mdbook build && cp demo/demo.gif book/
```

mdBook copies only what's in `docs/src/`, so the demo GIF, kept once in `demo/`, is
copied in after each build. For the same reason, the GIF on the front page shows only
in the built book, not when you read `docs/src/index.md` on GitHub. `mdbook serve`
rebuilds the book as you edit it, but each rebuild empties `book/` and drops the GIF:
run `cp demo/demo.gif book/` again after a rebuild to see it.

CI builds the book on every pull request, and checks every link between its pages,
and every `#anchor`, with [lychee](https://lychee.cli.rs/). Links to other sites
aren't checked. To run the same check after a build:

```sh
cargo install --locked --version =0.24.2 lychee
lychee --offline --include-fragments --exclude-path 'book/404\.html' book
```

### Keeping the book up to date

The book documents everything a user can rely on, so it changes with the code:

- **Update it in the same commit as the code**, as with the CHANGELOG entry, for any
  change a user would notice. That means the chapter that explains the feature, and
  the page that lists what changed:
  - an option: `reference/commands.md`;
  - an exit code, environment variable, file, URL or limit: its page under
    `reference/`;
  - a JSON field: the command's page under `json/`;
  - a config key or setting: `config.md`.
- **Give each fact one home.** Chapters explain how to do things; the reference pages,
  `json/` and `config.md` list every option, field and key. A page that needs a fact
  from another page links to it.
- **Keep the README an introduction**: what `subway` is, how to install it, a quick
  start, a line or two per chapter, and the data's attribution. A new feature gets a
  line there at most; the rest goes in the book.
- **Document the whole public interface** before it merges (see
  [Releases](#releases)): every option, setting, exit code and JSON field. Removing or
  renaming one needs a CHANGELOG entry, and for JSON, a new `schema`.
- **Show new output in an example** where a reader would want to see it, made as
  [Examples in the book](#examples-in-the-book) says. Skip an example only with a
  reason.
- **Fix the links when you rename a heading.** Other pages link to its anchor, and the
  link check finds the ones you miss.
- **Change help and the man page too.** `--help` comes from `src/cli.rs`, and the man
  page's ENVIRONMENT, FILES, EXIT STATUS and SEE ALSO sections from
  `xtask/src/man.rs`.
- **Write plainly**: short, specific sentences in the second person, headings in
  sentence case, and no marketing words. Use bold only for labels a reader scans for,
  and a contrast ("X, not Y") only where a reader would otherwise assume Y.

### Examples in the book

Every example of the program's output in the book and the README is real output, made
from the saved feeds in `tests/fixtures` with the test hooks (see "Test hooks for the
command-line tests" above), never typed or edited by hand. An HTML comment above each
example says how it was made, and `tests/book_examples.rs` runs every example again and
fails if the program's output no longer matches its block, byte for byte, naming the
file and line where they differ. It runs with the other tests under `--all-features`,
so CI checks the examples on Linux, macOS and Windows.

The comment is one command, as you'd type it in the repository's root:

```markdown
<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway union sq -->
```

The block right under it holds `$ ` and the command, without its variables, and on the
lines after that everything the command wrote to stdout and stderr, in the order it
wrote them. Words are quoted as in a POSIX shell: `'union sq'`, `"..."`, and
`$'ho\u200bme'` for a character you can't see.

For anything more, the comment is `<!-- example` alone on its line, then a
`key: value` on each line, then `-->` on a line of its own:

```markdown
<!-- example
setup: subway fav add home bedford av -l L -d up --walk 6
run: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway home
-->
```

| Key | What it does |
|---|---|
| `run: <command>` | A command whose output the block shows, after its `$` line. Several run in order, each with its `$` line. |
| `setup: <command>` | A command run first, whose output isn't shown. It must succeed. |
| `env: NAME=value ...` | Variables for every command of the example. |
| `config-file: above` | The config file holds the last `toml` block above the comment, before the first command runs. |
| `config-line: <text>` | A line of the config file, for a file the page doesn't show. One per line of the file, in order. |
| `views: <n>` | A watch run, stopped after its first `n` views (lines, with `--json`). |
| `shows: stdout`, `stderr` or `config-file` | The block holds only stdout, only stderr, or the config file as the commands left it, rather than both streams (`output`, the default). |
| `prompt: none` | No `$` lines: the block is only output. `prompt: <line>` shows that line in place of the command (with one `run:` only), as in `$ COLUMNS=40 subway bedford av \| cat`. |
| `filter: jq .` | Each line of output is JSON, shown laid out as `jq .` lays it out. |
| `tail: <n>` | Only the last `n` lines of output. |
| `path: <text>` | How the config file's path is shown (see below). |
| `skip: <reason>` | The example isn't checked, and why: output on a terminal, through `jq`, or from another program. Its other keys still say how it was made, for people. |
| `note: <text>` | Anything else a reader should know. The test ignores it. |

Every command runs in the repository's root with `COLUMNS=80` and `NO_COLOR=1`, unless
its variables say otherwise, and with a config directory of its own: `HOME`,
`XDG_CONFIG_HOME` and `APPDATA` all point at a new temporary directory, so examples
never see or change your favorites. Without `SUBWAY_FIXTURES`, the feeds are read from
an empty directory, so no example reaches the network. Wherever the config file's path
is printed, it's shown as `~/.config/subway/config.toml`, or as `path:` says.
`SUBWAY_FIXTURES` separates its folders with `:` on every system; the test changes that
to `;` on Windows.

The test lists the examples it skips, with their reasons, when it fails or when run
with `-- --nocapture`. Keep them few: an example the test runs can't go stale.

When a change alters output the book shows, have the test rewrite the blocks from what
the program now prints, as with the golden files, then review the diff and commit it
with the change:

```sh
SUBWAY_UPDATE_GOLDEN=1 cargo test --all-features --test book_examples
git diff README.md docs/src/
```

To add an example, write its comment and an empty block under it, a ` ```text ` line
and a ` ``` ` line, and fill the block the same way.

### Publishing

The site is published by `.github/workflows/pages.yml` when the release workflow
succeeds for a release tag, `vX.Y.Z` (pre-releases publish no book), and it's built
from the tagged commit. So a change to the book merged to `main` goes live with the
next release. The maintainer can also
publish `main`'s book in between, by running the workflow by hand. The mdBook and
lychee versions are pinned, with checksums, in `ci.yml` and `pages.yml`; Dependabot
doesn't update them.

Re-running the release workflow for an older tag, to retry a job say, publishes that
older release's book again, over the newest one. To put the newest back, run the Book
workflow by hand on the newest release tag.

## Commits

Small, focused commits make the history easy to review, bisect and revert.

- **One logical change per commit**: something you can describe in one sentence
  without "and". If the summary needs "and", split the commit. "Add station name
  normalization" is good; "Implement stations module" is too big.
- **Every commit builds and passes all the checks above.** Don't commit broken work
  to fix in the next commit. This keeps `git bisect` useful and lets any commit be
  reverted on its own.
- **Tests and docs go with the code**: tests in the same commit as the code they
  test, docs for an item in the same commit as the item.
- **Keep kinds of change apart:**
  - refactoring (no change in behavior) separate from changes in behavior;
  - formatting-only changes and renames in their own commits;
  - a new dependency with the first code that uses it, or on its own if the change is
    large, such as a lockfile refresh;
  - snapshot updates in the commit that caused them, never as a catch-all "update
    snapshots".
- **Messages:**
  - a summary line in the imperative mood ("Add", "Fix", not "Added"), at most about
    60 characters, with no trailing period;
  - a blank line, then a body that explains **why**, and anything that isn't obvious.
    The diff shows what changed.
- **Before committing,** run `cargo fmt`, Clippy and the tests, and read the staged
  diff (`git diff --cached`) to check that nothing unrelated slipped in.
- **Fix mistakes in the commit that made them, before you push.** If you find a
  mistake in an earlier commit on your branch, commit the fix with
  `git commit --fixup <commit>`, then fold it in with
  `git rebase --autosquash origin/main` before pushing (Git 2.44 or later does this
  without an interactive rebase). Check that each rewritten commit still passes the
  checks.
- **Once a pull request is open, don't rewrite its history.** Changes after review
  starts go in new commits, so reviewers can see what changed since they last looked.

## Pull requests

- Work on a branch. Pull requests are the only way into `main`, which is protected.
- A pull request is one coherent step. It can, and usually should, contain several
  small commits.
- Update the `Unreleased` section of [CHANGELOG.md](CHANGELOG.md) for anything a user
  would notice. It follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
  and becomes the release notes.
- Update the book for anything a user would notice, in the same commits as the code
  (see [Keeping the book up to date](#keeping-the-book-up-to-date)).
- Pull requests are merged with a **merge commit or a rebase, never squashed**, so the
  small commits survive in `main`'s history. (Squash merging is turned off.)
- The `CI passed` check must be green before a merge.
- Describe the change as [Writing in public](#writing-in-public) says. The pull
  request template has the headings.

## Writing in public

Pull requests, issues, comments, commit messages and release notes are public and
stay up after the work is done, so write them for someone who finds them later:

- **A pull request describes its change**: what it does and why, how it was checked,
  and what it leaves out. Name the issue it closes (`Closes #12`) and any pull request
  it depends on ("Depends on #80"). Leave out notes to whoever merges it, status
  updates, and the story of how it was written; say what the code does now.
- **An issue says what's wrong or missing** and what should happen instead, with the
  command and output that show it, and any open questions.
- **Refer only to what a reader can see**: issues, pull requests, commits, files and
  public pages. Leave out private notes, local paths and personal details.
- **Write plainly**, as in the book: short, specific sentences, no marketing words
  and no em dashes.

## Releases

Only the maintainer makes releases. Merging to `main` never publishes anything; pushing
a version tag does. The steps:

1. A release pull request moves the `Unreleased` section of CHANGELOG.md under the new
   version's heading and bumps `version` in Cargo.toml. It's merged like any other.
2. The maintainer tags the merge commit on `main` with the version, `vX.Y.Z`, and
   pushes the tag.
3. The release workflow (`.github/workflows/release.yml`, made with
   [dist](https://axodotdev.github.io/cargo-dist/) and configured in
   `dist-workspace.toml`) checks that the tag is on `main` and matches Cargo.toml, runs
   CI, and builds the archives and installers for every platform.
4. The maintainer approves the `release` environment, and the workflow creates the
   GitHub Release, with build provenance attestations for its files. Then, after a
   second approval for the job that holds the Homebrew tap's token, it updates the tap
   and publishes the crate to crates.io.

No crates.io token is stored anywhere: the crate uses crates.io's
[trusted publishing](https://crates.io/docs/trusted-publishing), which trusts
`release.yml` run in the `release` environment. The publishing job exchanges a
GitHub OIDC token for a crates.io token that expires within 30 minutes and is revoked
when the job ends. Renaming `release.yml` or the environment means updating the
crate's trusted publisher on crates.io first.

A tag with a pre-release part, such as `v0.1.0-rc.1`, makes a GitHub pre-release.
Homebrew and crates.io only get full releases, so after the second approval the
publishing job only rehearses: it checks the tap token is set and proves it can push
with a dry run, gets a crates.io token through trusted publishing, and pushes and
publishes nothing. So a pre-release tests both credentials before a release needs them.
A release candidate's pull request sets `version` in Cargo.toml to the pre-release
(`0.1.0-rc.1`); nothing else needs to change for it.

If publishing fails after the GitHub Release exists, don't tag again. Re-running a
failed job uses the workflow files of the tagged commit, not those on `main`. So a
problem outside the workflow, such as an expired tap token, crates.io's trusted
publisher settings or a network failure, is fixed by fixing it and re-running the job;
a fix to the workflow itself needs a new version.

Pull requests run the release workflow's builds too, without publishing anything, so a
change that breaks a release build shows up before a tag does.

Versions follow [Semantic Versioning](https://semver.org/). Until 1.0, minor versions
may change the command line. The command line, the config file format, the exit codes
and the JSON output (`--json`, documented field by field in the book's
[JSON chapter](https://ghaliomar.com/subway-cli/json.html)) are the public
interface; the Rust library inside the crate isn't, and can change in any release. The
JSON has a `schema` version of its own: adding a field keeps it, while removing or
renaming one, or changing what one means, raises it, with a CHANGELOG entry.
