//! Golden files: expected results kept as text in `tests/golden/`, one line per case,
//! or a `scenario` line followed by its results, for the tests that check many cases
//! at once, such as 1,200-odd station queries.
//!
//! A test checks its file case by case and reports every case that differs together;
//! a test that first checks the file's number of lines stops there if it's wrong.
//! When a change alters the results on purpose, run the test with
//! `SUBWAY_UPDATE_GOLDEN=1` to rewrite the file from what the code now gives, then
//! review the difference with `git diff` and commit it with the change. Any other
//! value, `0` included, checks as usual, and so the files are never rewritten in CI:
//! there, the value `1` is an error.

use std::path::Path;

/// Whether to rewrite the golden files rather than check them: only if
/// `SUBWAY_UPDATE_GOLDEN` is `1`.
///
/// # Panics
///
/// If `SUBWAY_UPDATE_GOLDEN` is `1` while `CI` is set: a test that rewrites its file
/// passes without checking anything, which CI must never do.
pub fn updating() -> bool {
    let update = std::env::var_os("SUBWAY_UPDATE_GOLDEN").is_some_and(|value| value == "1");
    assert!(
        !(update && std::env::var_os("CI").is_some()),
        "SUBWAY_UPDATE_GOLDEN=1 rewrites golden files instead of checking them, so it \
         can't be used in CI (CI is set)"
    );
    update
}

/// Rewrites `tests/golden/<name>` with `header` and then `lines`, each ending with a
/// newline.
pub fn write(name: &str, header: &str, lines: &[String]) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/golden")
        .join(name);
    let mut text = header.to_owned();
    for line in lines {
        text.push_str(line);
        text.push('\n');
    }
    std::fs::write(&path, text).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
}
