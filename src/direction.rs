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
