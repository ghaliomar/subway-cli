//! Drawing text for the terminal.
//!
//! The board and the alert lists are built from [`Text`]: lines of styled
//! [`Span`]s, measured in terminal columns. They are plain values, so layout is
//! tested without a terminal; [`Text::render`] turns a line into a string with or
//! without ANSI colors, and the caller decides which and where to write it.
//!
//! Routes are drawn as [badges](badge) in their official colors.

mod badge;
mod styled;

pub use anstyle::Style;
pub use badge::{badge, is_known_route, route_text};
pub use styled::{Span, Text, display_width};
