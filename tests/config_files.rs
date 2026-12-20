//! Config files `subway` must read: `fixtures/config/<case>.toml`, written for the
//! favorites in [`cases`].
//!
//! People upgrading keep their config file, and 0.1.0 users have files like these.
//! These tests check that `subway` reads each as its favorites, and writes exactly the
//! same text for them but for the header comment, which now mentions settings, so
//! `subway fav add` and `subway fav rm` keep the file's layout.
//!
//! One file can't be read: `emoji.toml` writes characters beyond U+FFFF, such as
//! emoji, as JSON surrogate pairs, which TOML forbids. See
//! [`surrogate_pairs_are_malformed`].

use std::path::{Path, PathBuf};

use subway::config::{Config, ConfigError, Favorite, Favorites, Stop, config_to_toml, load_config};
use subway::direction::Direction;

/// The config file for `case`.
fn fixture(case: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/config")
        .join(format!("{case}.toml"))
}

/// A favorite, from string slices.
fn favorite(station: &str, name: &str, lines: &[&str], direction: Option<Direction>) -> Favorite {
    Favorite::from(Stop {
        station: station.to_owned(),
        name: name.to_owned(),
        lines: lines.iter().map(|&line| line.to_owned()).collect(),
        direction,
        walk: None,
    })
}

/// Favorites from (name, favorite) pairs.
fn favorites<const N: usize>(entries: [(&str, Favorite); N]) -> Favorites {
    entries
        .into_iter()
        .map(|(name, favorite)| (name.to_owned(), favorite))
        .collect()
}

/// The header comment of the files written by 0.1.0, the first line of each file.
const OLD_HEADER: &str = "# subway favorites — edit freely, or use `subway fav add/rm`.\n";

/// The header comment `subway` writes now, in its place.
const HEADER: &str = "# subway's config file: favorites and [settings]. Edit freely, but\n\
                      # `subway fav add`, `fav rm` and `fav default` rewrite it without comments.\n";

/// The text `subway` writes for the same favorites as the config file for `case`:
/// the file's text, with the header comment written now.
fn written_now(case: &str) -> String {
    let text = std::fs::read_to_string(fixture(case)).unwrap();
    let rest = text
        .strip_prefix(OLD_HEADER)
        .unwrap_or_else(|| panic!("case {case} has no header: {text}"));
    format!("{HEADER}{rest}")
}

/// The made-up favorites of each config file. "emoji" is left out: it can't be read
/// ([`surrogate_pairs_are_malformed`]).
fn cases() -> Vec<(&'static str, Favorites)> {
    use Direction::{North, South};
    vec![
        // The favorites of the round-trip test in `src/config.rs`.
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

/// CFG-2: each config file reads as its favorites.
#[test]
fn files_read_as_their_favorites() {
    for (case, expected) in cases() {
        assert_eq!(
            load_config(&fixture(case)).unwrap(),
            Config::from(expected),
            "case {case}"
        );
    }
}

/// CFG-5: for the same favorites, `subway` writes exactly the config file's text, but
/// for the header comment.
#[test]
fn writes_the_same_text() {
    for (case, favorites) in cases() {
        assert_eq!(
            config_to_toml(&Config::from(favorites)),
            written_now(case),
            "case {case}"
        );
    }
}

/// CFG-3, CFG-5: a file with emoji escaped as JSON surrogate pairs isn't valid TOML,
/// so it's reported as malformed rather than read. For the same favorites, `subway`
/// writes TOML's 8-digit escape instead, which reads back correctly; everything else
/// in the file is the same, but for the header comment.
#[test]
fn surrogate_pairs_are_malformed() {
    let result = load_config(&fixture("emoji"));
    assert!(
        matches!(result, Err(ConfigError::Malformed { .. })),
        "{result:?}"
    );

    let text = written_now("emoji");
    let written = config_to_toml(&Config::from(emoji_favorites()));
    // The surrogate pair for U+1F687, and TOML's escape for it.
    let (surrogates, toml_escape) = (concat!(r"\u", "d83d", r"\u", "de87"), r"\U0001f687");
    assert!(text.contains(surrogates), "{text}");
    assert_eq!(written, text.replace(surrogates, toml_escape));
}
