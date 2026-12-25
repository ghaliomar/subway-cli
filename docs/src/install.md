# Installing

`subway` is a single program. It needs no runtime installed alongside it, and there's
nothing to set up: no API key and no account. The package is called `subway-cli`; the
command it installs is `subway`.

**Homebrew** (macOS, Linux)

```sh
brew install ghaliomar/tap/subway-cli
```

**Shell installer** (macOS, Linux)

```sh
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/ghaliomar/subway-cli/releases/latest/download/subway-cli-installer.sh | sh
```

**PowerShell installer** (Windows)

```powershell
irm https://github.com/ghaliomar/subway-cli/releases/latest/download/subway-cli-installer.ps1 | iex
```

**cargo-binstall**, a prebuilt program

```sh
cargo binstall subway-cli
```

**crates.io**, built from source

```sh
cargo install --locked subway-cli
```

**Direct download:** archives for macOS, Linux and Windows are on the
[releases page](https://github.com/ghaliomar/subway-cli/releases); see
[Direct download](#direct-download).

What each one puts on your computer:

| Channel | Program | Man page | Completions | Where `subway` goes |
|---|---|---|---|---|
| Homebrew | yes | yes | bash, zsh, fish | Homebrew's `bin` folder |
| Shell or PowerShell installer | yes | no | no | `~/.local/bin` (`%USERPROFILE%\.local\bin`) |
| cargo-binstall | yes | no | no | `~/.cargo/bin` |
| `cargo install` | yes | no | no | `~/.cargo/bin` |
| Archive | yes | in the archive | in the archive, for all five shells | wherever you put it |

Where the completions or the man page don't come with it, `subway` can print the
completions itself, and every archive has the man page: see
[Shell completions](#shell-completions) and [The man page](#the-man-page).

Once it's installed, `subway --version` says which version you have:

<!-- example: subway --version -->
```text
$ subway --version
subway 0.3.0
```

## Homebrew

On macOS or Linux with [Homebrew](https://brew.sh):

```sh
brew install ghaliomar/tap/subway-cli
```

The formula lives in the tap [ghaliomar/homebrew-tap](https://github.com/ghaliomar/homebrew-tap),
which `brew` taps for you, and installs the prebuilt program from the GitHub release.
It also installs the man page, so `man subway` works, and the bash, zsh and fish
completions, which your shell loads if it's set up for
[Homebrew's completions](https://docs.brew.sh/Shell-Completion).

## Shell and PowerShell installers

On macOS or Linux:

```sh
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/ghaliomar/subway-cli/releases/latest/download/subway-cli-installer.sh | sh
```

On Windows, in PowerShell:

```powershell
irm https://github.com/ghaliomar/subway-cli/releases/latest/download/subway-cli-installer.ps1 | iex
```

Each downloads the archive for your system from the latest release and puts `subway`
in `~/.local/bin` (`%USERPROFILE%\.local\bin` on Windows). Neither installs the man
page or the completions.

The shell installer checks the archive's SHA-256 checksum before installing it, but
only if your system has the `sha256sum` command; without it, the installer says it's
skipping the check and installs anyway. The PowerShell installer doesn't check the
checksum. To check a download yourself, see [Verifying a download](#verifying-a-download).

The installer also makes sure that folder is in your `PATH`:

- On macOS and Linux, it writes a small script, `~/.config/subway-cli/env.sh` (and
  `env.fish` for fish), that adds the folder to `PATH` when it's missing. Then it adds
  a line that runs the script to your shell's startup files: `.profile`, whichever of
  `.bashrc`, `.bash_profile` and `.bash_login` you have, `.zshrc` (or `.zshenv`, if
  that's the one you have), and fish's `~/.config/fish/conf.d/subway-cli.env.fish`.
  Open a new terminal to pick it up.
- On Windows, it adds the folder to your user `Path` in the registry, if it isn't
  there already. Open a new terminal window to pick it up.

Two environment variables change this, for both installers:

- `SUBWAY_CLI_NO_MODIFY_PATH=1` leaves `PATH` and your startup files alone.
- `SUBWAY_CLI_INSTALL_DIR=<folder>` puts `subway` in that folder instead.

```sh
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/ghaliomar/subway-cli/releases/latest/download/subway-cli-installer.sh | SUBWAY_CLI_NO_MODIFY_PATH=1 sh
```

The installers have no self-updater: to update, run the installer again.

## cargo-binstall

If you have [cargo-binstall](https://github.com/cargo-bins/cargo-binstall):

```sh
cargo binstall subway-cli
```

It downloads the prebuilt program for your system from the GitHub release, rather
than building it, and puts it in `~/.cargo/bin`, like `cargo install`.

## Direct download

Each [release](https://github.com/ghaliomar/subway-cli/releases) has an archive for
each system:

| System | Archive |
|---|---|
| macOS, Apple silicon | `subway-cli-aarch64-apple-darwin.tar.xz` |
| macOS, Intel | `subway-cli-x86_64-apple-darwin.tar.xz` |
| Linux, x86-64 | `subway-cli-x86_64-unknown-linux-musl.tar.xz` |
| Linux, ARM64 | `subway-cli-aarch64-unknown-linux-musl.tar.xz` |
| Windows, x86-64 | `subway-cli-x86_64-pc-windows-msvc.zip` |

Every archive holds:

- the program, `subway` (`subway.exe` on Windows);
- the man page, `subway.1`;
- the completion scripts, in `completions/`: `subway.bash`, `_subway` (zsh),
  `subway.fish`, `_subway.ps1` (PowerShell) and `subway.elv` (Elvish);
- `README.md`, `CHANGELOG.md` and `LICENSE`.

Before you unpack an archive, check that it's the one the release built: see
[Verifying a download](#verifying-a-download).

A `.tar.xz` archive unpacks into a folder of its own name; the Windows `.zip` holds the
files directly. Put the program in a folder in your `PATH`, for example:

```sh
tar -xJf subway-cli-aarch64-apple-darwin.tar.xz
mkdir -p ~/.local/bin
mv subway-cli-aarch64-apple-darwin/subway ~/.local/bin/
```

On macOS, an archive downloaded with a web browser is marked as downloaded from the
internet, and macOS may then refuse to run `subway`, which isn't signed by an
identified developer. Once you've checked the archive, removing the mark lets it run:
`xattr -d com.apple.quarantine ~/.local/bin/subway`. Homebrew and the shell installer
download with their own tools, so they don't need this.

## From source

You need [Rust](https://rustup.rs) 1.100 or newer, and a C compiler for
[aws-lc-rs](https://aws.github.io/aws-lc-rs/requirements/index.html), the
cryptography library behind the secure connection to the MTA (on macOS, the Xcode
Command Line Tools: `xcode-select --install`). Then, from crates.io:

```sh
cargo install --locked subway-cli
```

Or, for the latest unreleased code:

```sh
cargo install --locked --git https://github.com/ghaliomar/subway-cli subway-cli
```

Either puts `subway` in `~/.cargo/bin`. `--locked` builds with the exact dependency
versions recorded in the project's `Cargo.lock`, which are the ones it was tested with.
A build from source has no man page or completions: `subway completions` prints the
completions, and a clone of the repository can build the man page (see
[The man page](#the-man-page)).

## Verifying a download

Every release file comes with two ways to check it: a SHA-256 checksum, and GitHub's
build provenance attestation. They check different things. A checksum catches a
download that was damaged or isn't the file the release page lists, but it comes from
the same page as the archive, so it can't show who built it. The attestation shows
where the file came from.

**Checksums.** Next to each archive on the release page is a `.sha256` file with its
checksum, and `sha256.sum` lists them all. Download the archive and its `.sha256` file
into the same folder, then:

<!-- example
skip: checks a release's download, not subway's output
note: shasum, in a folder holding the v0.3.0 release's subway-cli-aarch64-apple-darwin.tar.xz and its .sha256 file, on macOS
-->
```text
$ shasum -a 256 -c subway-cli-aarch64-apple-darwin.tar.xz.sha256
subway-cli-aarch64-apple-darwin.tar.xz: OK
```

On Linux, `sha256sum -c` does the same. In PowerShell, compare
`(Get-FileHash subway-cli-x86_64-pc-windows-msvc.zip).Hash` with the checksum in the
`.sha256` file (the comparison ignores case).

**Attestations.** The release workflow attests every file it publishes, including the
archives, installers and checksum files. An attestation is a signed record, kept by
GitHub, that the file was built by `subway-cli`'s release workflow from the tagged
commit. To verify one with the [GitHub CLI](https://cli.github.com):

```sh
gh attestation verify subway-cli-aarch64-apple-darwin.tar.xz --repo ghaliomar/subway-cli \
  --signer-workflow ghaliomar/subway-cli/.github/workflows/release.yml
```

It exits with an error if the file doesn't match an attestation signed by the
repository's release workflow.

Homebrew checks each archive's checksum itself, against the one written into the
formula. The shell installer does the same, against the checksum written into it, when
`sha256sum` is there (see [Shell and PowerShell installers](#shell-and-powershell-installers)).

## Updating

| Channel | Update with |
|---|---|
| Homebrew | `brew upgrade subway-cli` |
| Shell or PowerShell installer | the same installer command again |
| cargo-binstall | `cargo binstall subway-cli` again |
| `cargo install` | the same command with `--force` |
| Archive | download the new archive and replace the program |

[CHANGELOG.md](https://github.com/ghaliomar/subway-cli/blob/main/CHANGELOG.md) lists
the changes in each version. Your config file carries over;
[Older and newer versions](config/rewrites.md#older-and-newer-versions) notes what
changed in it between versions.

If you saved the completions to a file, save them again after updating, so they offer
the new version's options. Homebrew does this for you.

## Uninstalling

| Channel | Remove with |
|---|---|
| Homebrew | `brew uninstall subway-cli` (then `brew untap ghaliomar/tap`, if you use nothing else from it) |
| `cargo install` or cargo-binstall | `cargo uninstall subway-cli` |
| Archive | delete the program, and any completions or man page you copied |

For the shell installer, delete `~/.local/bin/subway` and the installer's folder,
`~/.config/subway-cli`, which holds the `PATH` scripts and an install receipt. Then
delete the lines that run `~/.config/subway-cli/env.sh` from your startup files (with
fish, delete `~/.config/fish/conf.d/subway-cli.env.fish`). If `XDG_CONFIG_HOME` was
set when you installed, the installer's folder is `$XDG_CONFIG_HOME/subway-cli`.

For the PowerShell installer, delete `%USERPROFILE%\.local\bin\subway.exe` and the
installer's receipt folder, `%LOCALAPPDATA%\subway-cli`. If nothing else is in
`%USERPROFILE%\.local\bin`, you can also remove it from your user `Path` (Settings,
"Edit environment variables for your account").

None of these deletes your favorites and settings. They're in `subway`'s own config
folder, `~/.config/subway` (`%APPDATA%\subway` on Windows), which isn't the
installer's `subway-cli` folder. Delete it too if you want them gone;
[The config file](config.md#where-it-is) says exactly where it is.

## Shell completions

`subway completions <shell>` prints a completion script for bash, zsh, fish,
PowerShell or Elvish. Save it where your shell looks for completions:

```sh
subway completions bash > ~/.local/share/bash-completion/completions/subway
subway completions zsh > ~/.zfunc/_subway      # with ~/.zfunc in fpath before compinit
subway completions fish > ~/.config/fish/completions/subway.fish
subway completions powershell >> $PROFILE
subway completions elvish >> ~/.config/elvish/rc.elv
```

- **bash** loads files from `~/.local/share/bash-completion/completions` through the
  bash-completion package.
- **zsh** needs the folder in `fpath` before `compinit` runs. In `~/.zshrc`:

  ```sh
  fpath=(~/.zfunc $fpath)
  autoload -Uz compinit && compinit
  ```

- **fish** loads `~/.config/fish/completions` by itself.
- **PowerShell** and **Elvish** run the script from your profile or `rc.elv` each time
  they start.

The archives' `completions/` folder holds the same scripts, one per shell, as files:
`subway.bash`, `_subway` (zsh), `subway.fish`, `_subway.ps1` and `subway.elv`. Each is
exactly what `subway completions <shell>` prints. Homebrew installs the bash, zsh and
fish ones itself.

## The man page

`subway` has one man page, `subway.1`, for the whole program: NAME, SYNOPSIS,
DESCRIPTION, OPTIONS, then COMMANDS with each command's help (`fav`'s subcommands
included), EXAMPLES, ENVIRONMENT, FILES, EXIT STATUS and SEE ALSO. Most of it is the
same text as `--help`.

- Homebrew installs it: `man subway`.
- Every release archive includes it. Read it where it is with `man ./subway.1`, or copy
  it into a `man1` folder that `man` searches, such as `/usr/local/share/man/man1`.
- From a clone of the repository, you can build it with `cargo xtask man target/man`
  and read it with `man target/man/subway.1`.

The same help is always in the program: `subway --help` lists the commands, and
`subway help <command>` explains each one.

## Supported platforms

Prebuilt programs are made for:

| System | Processor | Target |
|---|---|---|
| macOS | Apple silicon | `aarch64-apple-darwin` |
| macOS | Intel | `x86_64-apple-darwin` |
| Linux, any distribution | x86-64 | `x86_64-unknown-linux-musl` |
| Linux, any distribution | ARM64 | `aarch64-unknown-linux-musl` |
| Windows | x86-64 | `x86_64-pc-windows-msvc` |

The Linux programs are statically linked, so they run on any distribution. On any
other system, build from source with Rust 1.100 or newer and a C compiler, as in
[From source](#from-source).

On Windows, use [Windows Terminal](https://aka.ms/terminal): the board's symbols
(↑ ↓ ⚠ ◆) may not display in the old console window.
