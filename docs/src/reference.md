# Reference

The facts in one place: what `subway` accepts, what it reads and writes, what it
prints where, and what it promises to keep the same. The other chapters explain how to
use each command; these pages list things, so you can look one up.

- [Commands and options](reference/commands.md): every command, option and value
  rule, each linked to the chapter that explains it.
- [Exit codes](reference/exit-codes.md): what 0, 1 and 2 mean, case by case.
- [Colors, width and text](reference/terminal.md): when `subway` uses colors, how
  wide it lays out its output, New York time, and what it removes from text before it
  reaches your terminal.
- [Environment variables](reference/environment.md): every variable `subway` reads,
  including the proxy and certificate variables its HTTP client reads.
- [Files and network](reference/files-and-network.md): the files it reads and
  writes, the addresses it fetches, timeouts, size limits, HTTPS and certificates.
- [Data sources and attribution](reference/data.md): where the trains, alerts and
  stations come from, what's bundled, and how it's kept up to date.
- [Troubleshooting](reference/troubleshooting.md): common problems and what to do
  about them.
- [Versioning and the public interface](reference/versioning.md): what a new
  version may change, and what scripts can rely on.
- [The project](reference/project.md): contributing, security, the changelog, the
  issue tracker and the license.

The man page and shell completions are covered in
[Installing](install.md), with the other things you set up once.
