//! Railroad directions: the MTA's north and south.
//!
//! Every subway track has a **railroad direction**, north or south ([`Direction`]).
//! It is a convention, not a compass bearing. In Brooklyn, railroad north usually means
//! towards Manhattan, even where the line runs east and west; in Queens it more often
//! means away from Manhattan. Each platform carries the sign text for both directions
//! ([`Platform::label`](crate::stations::Platform::label)), such as "Manhattan" and
//! "Canarsie - Rockaway Parkway" at Bedford Av, and that text is what riders recognize.

/// A railroad direction: the MTA's north or south for a track.
///
/// This often differs from compass direction (see the [module docs](self)), so show
/// riders the platform's [label](crate::stations::Platform::label) rather than "north"
/// or "south".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Direction {
    /// Railroad north: the `N` in realtime stop IDs such as `635N`. Uptown, in Manhattan.
    North,
    /// Railroad south: the `S` in realtime stop IDs such as `635S`. Downtown, in Manhattan.
    South,
}

impl Direction {
    /// The MTA's letter for the direction: `N` or `S`, as in realtime stop IDs and the
    /// config file.
    ///
    /// ```
    /// use subway::direction::Direction;
    ///
    /// assert_eq!(Direction::North.letter(), "N");
    /// ```
    #[must_use]
    pub fn letter(self) -> &'static str {
        match self {
            Direction::North => "N",
            Direction::South => "S",
        }
    }
}

/// A word that isn't one of the direction words [`parse`] accepts.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("unknown direction {0:?}")]
pub struct UnknownDirection(pub String);

/// Parses a direction word, as typed after `-d` or written in the config file (CLI-6).
///
/// Returns the direction, or `None` for "both". Case and surrounding spaces don't
/// matter:
///
/// | Words | Result |
/// |---|---|
/// | `n` `up` `north` `uptown` | [`Direction::North`] |
/// | `s` `down` `south` `downtown` | [`Direction::South`] |
/// | `both` | `None` |
///
/// "Up" and "uptown" mean railroad north even outside Manhattan: riders use them for
/// the direction, whatever the borough.
///
/// ```
/// use subway::direction::{parse, Direction};
///
/// assert_eq!(parse("up"), Ok(Some(Direction::North)));
/// assert_eq!(parse("Downtown"), Ok(Some(Direction::South)));
/// assert_eq!(parse("both"), Ok(None));
/// assert!(parse("sideways").is_err());
/// ```
///
/// # Errors
///
/// [`UnknownDirection`] for any other word.
pub fn parse(word: &str) -> Result<Option<Direction>, UnknownDirection> {
    match word.trim().to_lowercase().as_str() {
        "n" | "up" | "north" | "uptown" => Ok(Some(Direction::North)),
        "s" | "down" | "south" | "downtown" => Ok(Some(Direction::South)),
        "both" => Ok(None),
        _ => Err(UnknownDirection(word.to_owned())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// CLI-6: every direction word, in any case.
    #[test]
    fn direction_words() {
        for word in ["n", "up", "north", "uptown", "N", "Up", "NORTH", "UpTown"] {
            assert_eq!(parse(word), Ok(Some(Direction::North)), "{word:?}");
        }
        for word in [
            "s", "down", "south", "downtown", "S", "Down", "SOUTH", "DownTown",
        ] {
            assert_eq!(parse(word), Ok(Some(Direction::South)), "{word:?}");
        }
        for word in ["both", "Both", "BOTH"] {
            assert_eq!(parse(word), Ok(None), "{word:?}");
        }
    }

    /// CLI-6: surrounding spaces are ignored, as in the Python version.
    #[test]
    fn surrounding_spaces() {
        assert_eq!(parse(" UP "), Ok(Some(Direction::North)));
        assert_eq!(parse("\tdown\n"), Ok(Some(Direction::South)));
    }

    /// CLI-6: anything else is an error that keeps the word as given.
    #[test]
    fn unknown_words() {
        for word in ["", "sideways", "u", "northbound", "up town", "1", "nn"] {
            assert_eq!(
                parse(word),
                Err(UnknownDirection(word.to_owned())),
                "{word:?}"
            );
        }
        assert_eq!(
            UnknownDirection("sideways".to_owned()).to_string(),
            r#"unknown direction "sideways""#
        );
    }
}
