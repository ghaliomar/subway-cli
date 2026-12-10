//! `cargo xtask completions <dir>`: writes a completion script for each shell that
//! `subway completions` supports, for release archives and package managers that
//! install completions from files.
//!
//! The scripts are generated from the same command-line definitions as `subway
//! completions <shell>`, so each file is what that command prints. The file names are
//! the usual ones for each shell: `subway.bash`, `_subway` (zsh), `subway.fish`,
//! `_subway.ps1` (PowerShell) and `subway.elv` (Elvish).

use std::path::{Path, PathBuf};

use anyhow::Context as _;
use clap::{CommandFactory as _, ValueEnum as _};
use clap_complete::{Generator as _, Shell};

/// The command the scripts complete: the binary's name.
const BIN_NAME: &str = "subway";

/// Writes every shell's completion script into `out_dir`, creating it if needed, and
/// returns the files' paths.
pub fn run(out_dir: &Path) -> anyhow::Result<Vec<PathBuf>> {
    std::fs::create_dir_all(out_dir)
        .with_context(|| format!("couldn't create {}", out_dir.display()))?;
    let mut written = Vec::new();
    for &shell in Shell::value_variants() {
        // Built in memory, then written: `clap_complete` panics if writing fails, and
        // an error naming the file is more useful.
        let mut script = Vec::new();
        clap_complete::generate(
            shell,
            &mut subway::cli::Cli::command(),
            BIN_NAME,
            &mut script,
        );
        let path = out_dir.join(shell.file_name(BIN_NAME));
        std::fs::write(&path, script)
            .with_context(|| format!("couldn't write {}", path.display()))?;
        println!("Wrote {}", path.display());
        written.push(path);
    }
    Ok(written)
}
