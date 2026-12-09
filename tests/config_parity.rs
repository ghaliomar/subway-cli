//! Config files are compatible with the Python version of `subway`.
//!
//! People upgrading from the Python version keep their config file, and the Rust
//! version rewrites it when favorites change. `fixtures/config/<case>.toml` are files the
//! Python version wrote for the favorites in [`cases`]. These tests check that the Rust
//! version reads each as the same favorites, and writes exactly the same text for them.
//!
//! The other direction, the Python version reading files the Rust version wrote, is
//! checked by the script that generated the fixtures; it's kept outside this repository,
//! with the private notes for the port. It runs [`write_rust_configs`] to get the Rust
//! version's files.
//!
//! One known difference: the Python version wrote characters beyond U+FFFF, such as
//! emoji, as JSON surrogate pairs, which TOML forbids, so it couldn't read those files
//! back itself. See [`emoji_differs_from_python`].

use std::path::{Path, PathBuf};

use subway::config::{ConfigError, Favorite, Favorites, favorites_to_toml, load_favorites};
use subway::direction::Direction;

/// The fixture written by the Python version for `case`.
fn fixture(case: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/config")
        .join(format!("{case}.toml"))
}

/// A favorite, from string slices.
fn favorite(station: &str, name: &str, lines: &[&str], direction: Option<Direction>) -> Favorite {
    Favorite {
        station: station.to_owned(),
        name: name.to_owned(),
        lines: lines.iter().map(|&line| line.to_owned()).collect(),
        direction,
    }
}

/// Favorites from (name, favorite) pairs.
fn favorites<const N: usize>(entries: [(&str, Favorite); N]) -> Favorites {
    entries
        .into_iter()
        .map(|(name, favorite)| (name.to_owned(), favorite))
        .collect()
}

/// The made-up favorites of each fixture, the same as in the generating script.
/// "emoji" is left out: it's the known difference.
fn cases() -> Vec<(&'static str, Favorites)> {
    use Direction::{North, South};
    vec![
        // The favorites of the Python tests' test_round_trip.
        (
            "basic",
            favorites([
                ("home", favorite("L08", "Bedford Av", &["L"], Some(North))),
                ("work", favorite("635", "14 St-Union Sq", &[], None)),
                (
                    r#"odd "name""#,
                    favorite("R20", r#"Quote "test""#, &["N", "Q"], None),
                ),
            ]),
        ),
        // Every combination of fields, and names that need quoting as TOML keys.
        (
            "full",
            favorites([
                ("home", favorite("L08", "Bedford Av", &["L"], Some(North))),
                (
                    "work commute",
                    favorite("R20", "14 St-Union Sq", &["N", "Q", "R", "W"], Some(South)),
                ),
                ("a.b", favorite("A32", "W 4 St-Wash Sq", &[], None)),
                ("1", favorite("635", "", &[], None)),
                (
                    "[weird]",
                    favorite("86 st lex", "", &["4", "5", "6"], Some(South)),
                ),
                ("café", favorite("R16", "Times Sq-42 St", &["N"], None)),
                ("", favorite("G22", "", &[], Some(North))),
                ("gym", favorite("court sq", "", &["G", "7"], None)),
            ]),
        ),
        // Every escape the writer produces.
        (
            "escapes",
            favorites([
                (
                    "quote\"key\\",
                    favorite("st\"ation\\", "back\\slash", &["A\"", "B\\"], Some(North)),
                ),
                (
                    "controls",
                    favorite(
                        "x\ty",
                        "line1\nline2\r\u{8}\u{c}\u{0}\u{1}\u{1f}\u{7f}",
                        &[],
                        None,
                    ),
                ),
                (
                    "unicode — ü",
                    favorite("Ø", "Café — 東京 ñ", &["É"], Some(South)),
                ),
            ]),
        ),
        ("empty", Favorites::new()),
    ]
}

/// The emoji case's favorites.
fn emoji_favorites() -> Favorites {
    favorites([("🚇", favorite("L08", "Train 🚇", &["L"], None))])
}

/// CFG-2: files the Python version wrote read as the favorites it was given.
#[test]
fn python_files_read_the_same() {
    for (case, expected) in cases() {
        assert_eq!(
            load_favorites(&fixture(case)).unwrap(),
            expected,
            "case {case}"
        );
    }
}

/// CFG-5: for the same favorites, the Rust version writes exactly the Python version's
/// text.
#[test]
fn rust_writes_the_same_text() {
    for (case, favorites) in cases() {
        let python_text = std::fs::read_to_string(fixture(case)).unwrap();
        assert_eq!(favorites_to_toml(&favorites), python_text, "case {case}");
    }
}

/// CFG-5: the one known difference. The Python version escaped emoji as surrogate
/// pairs, which TOML forbids, so neither version can read that file. The Rust version
/// writes TOML's 8-digit escape instead, which both read correctly. Everything else in
/// the file is the same.
#[test]
fn emoji_differs_from_python() {
    let result = load_favorites(&fixture("emoji"));
    assert!(
        matches!(result, Err(ConfigError::Malformed { .. })),
        "{result:?}"
    );

    let python_text = std::fs::read_to_string(fixture("emoji")).unwrap();
    let rust_text = favorites_to_toml(&emoji_favorites());
    // Python's surrogate pair for U+1F687, and TOML's escape for it.
    let (surrogates, toml_escape) = (concat!(r"\u", "d83d", r"\u", "de87"), r"\U0001f687");
    assert!(python_text.contains(surrogates), "{python_text}");
    assert_eq!(rust_text, python_text.replace(surrogates, toml_escape));
}

/// Writes the Rust version's file for every case, including "emoji", into the
/// directory named by `SUBWAY_PARITY_DIR`, for the generating script to read with the
/// Python version. Ignored unless run by name; it writes nowhere else.
#[test]
#[ignore = "run by the config parity script"]
fn write_rust_configs() {
    let dir = std::env::var_os("SUBWAY_PARITY_DIR").expect("SUBWAY_PARITY_DIR is set");
    let dir = PathBuf::from(dir);
    let all = cases().into_iter().chain([("emoji", emoji_favorites())]);
    for (case, favorites) in all {
        subway::config::save_favorites(&dir.join(format!("{case}.toml")), &favorites).unwrap();
    }
}
